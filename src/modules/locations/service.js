'use strict';
const { get, run, all } = require('../../db/sqlite');
const { nowIso } = require('../../utils/http');
const {
  validateLatitude, validateLongitude, validateAccuracy, validateAudience,
  parseFutureExpiry, SHARE_AUDIENCES, LIMITS, ValidationError,
} = require('../../utils/validation');

// The contract requires a marker to disappear everywhere after 60 seconds
// without a fresh GPS update.
const STALE_AFTER_MS = 60 * 1000;
const DEFAULT_SHARE_MS = 2 * 60 * 60 * 1000;

function normalizeAudience(v) {
  return validateAudience(v, { allowNone: true, required: false });
}

function isExpired(expiresAt, now = Date.now()) {
  if (!expiresAt) return false;
  const ms = Date.parse(expiresAt);
  return Number.isFinite(ms) && ms <= now;
}

function isStale(recordedAt, now = Date.now()) {
  const ms = Date.parse(recordedAt);
  return !Number.isFinite(ms) || now - ms > STALE_AFTER_MS;
}

function normalizeSelectedUserIds(value) {
  if (value == null) return null;
  if (!Array.isArray(value)) throw new ValidationError('selectedUserIds must be an array');
  const ids = [];
  const seen = new Set();
  for (const raw of value) {
    const id = Number(raw);
    if (!Number.isInteger(id) || id <= 0) throw new ValidationError('selectedUserIds contains an invalid user id');
    if (seen.has(id)) continue;
    seen.add(id);
    ids.push(id);
  }
  if (ids.length > LIMITS.selectedAudienceMax) {
    throw new ValidationError(`selectedUserIds exceeds the maximum of ${LIMITS.selectedAudienceMax}`);
  }
  return ids;
}

async function getSelectedViewerIds(userId) {
  const rows = await all('SELECT viewer_id FROM location_audience_members WHERE user_id = ? ORDER BY viewer_id', [userId]);
  return rows.map((row) => row.viewer_id);
}

async function replaceSelectedViewerIds(userId, viewerIds, now = nowIso()) {
  await run('DELETE FROM location_audience_members WHERE user_id = ?', [userId]);
  for (const viewerId of viewerIds || []) {
    await run(
      'INSERT OR IGNORE INTO location_audience_members(user_id, viewer_id, created_at) VALUES (?, ?, ?)',
      [userId, viewerId, now]
    );
  }
}

async function assertSelectableUsers(userId, viewerIds) {
  if (!viewerIds.length) throw new ValidationError('Select at least one person for the selected audience');
  const placeholders = viewerIds.map(() => '?').join(',');
  const rows = await all(
    `SELECT id FROM users
     WHERE id IN (${placeholders})
       AND id <> ?
       AND is_active = 1
       AND approval_status = 'approved'`,
    [...viewerIds, userId]
  );
  if (rows.length !== viewerIds.length) {
    throw new ValidationError('One or more selected users are unavailable');
  }
}

async function cleanupStale(now = nowIso()) {
  const cutoff = new Date(Date.now() - STALE_AFTER_MS).toISOString();
  await run('DELETE FROM live_locations WHERE expires_at IS NOT NULL AND expires_at <= ?', [now]);
  await run('DELETE FROM live_locations WHERE recorded_at <= ?', [cutoff]);
  await run(
    `UPDATE sharing_preferences SET is_sharing = 0, audience = 'none', expires_at = NULL, updated_at = ?
     WHERE is_sharing = 1 AND expires_at IS NOT NULL AND expires_at <= ?`,
    [now, now]
  );
}

async function sweepStale() {
  const now = nowIso();
  const cutoff = new Date(Date.now() - STALE_AFTER_MS).toISOString();
  const stale = await all(
    `SELECT DISTINCT user_id FROM live_locations
     WHERE (expires_at IS NOT NULL AND expires_at <= ?) OR recorded_at <= ?`,
    [now, cutoff]
  );
  await cleanupStale(now);
  return stale.map((row) => row.user_id);
}

async function getPrefs(userId) {
  await cleanupStale();
  const prefs = await get('SELECT * FROM sharing_preferences WHERE user_id = ?', [userId]);
  if (!prefs) return null;
  prefs.selectedUserIds = await getSelectedViewerIds(userId);
  prefs.paused = !prefs.is_sharing && prefs.audience !== 'none';
  return prefs;
}

async function setPrefs(userId, { isSharing, audience, expiresAt, durationMinutes, selectedUserIds } = {}) {
  const sharing = !!isSharing;
  const existing = await get('SELECT * FROM sharing_preferences WHERE user_id = ?', [userId]);
  let nextAudience = 'none';
  let nextExpiry = null;
  let nextSelected = [];

  if (sharing) {
    const requested = normalizeAudience(
      audience != null
        ? audience
        : (existing && existing.audience !== 'none' ? existing.audience : 'all_authenticated')
    );
    if (!requested || requested === 'none' || !SHARE_AUDIENCES.has(requested)) {
      throw Object.assign(new Error('Select a valid sharing audience'), { status: 400, code: 'VALIDATION' });
    }
    nextAudience = requested;

    const existingExpiry = existing && existing.expires_at && !isExpired(existing.expires_at)
      ? existing.expires_at
      : null;
    nextExpiry = parseFutureExpiry({ expiresAt, durationMinutes }, { required: false, maxDays: 1 })
      || existingExpiry
      || new Date(Date.now() + DEFAULT_SHARE_MS).toISOString();

    if (requested === 'selected') {
      const requestedIds = selectedUserIds !== undefined
        ? normalizeSelectedUserIds(selectedUserIds)
        : await getSelectedViewerIds(userId);
      nextSelected = requestedIds || [];
      await assertSelectableUsers(userId, nextSelected);
    }
  }

  const now = nowIso();
  await run(
    `INSERT INTO sharing_preferences(user_id, is_sharing, audience, expires_at, updated_at)
     VALUES (?, ?, ?, ?, ?) ON CONFLICT(user_id) DO UPDATE SET
     is_sharing=excluded.is_sharing, audience=excluded.audience,
     expires_at=excluded.expires_at, updated_at=excluded.updated_at`,
    [userId, sharing ? 1 : 0, nextAudience, nextExpiry, now]
  );

  if (sharing && nextAudience === 'selected') {
    await replaceSelectedViewerIds(userId, nextSelected, now);
  } else if (!sharing || nextAudience !== 'selected') {
    // Keeping stale recipient lists would be a privacy surprise if the user
    // later switches back to "selected".
    await replaceSelectedViewerIds(userId, [], now);
  }

  if (!sharing) await run('DELETE FROM live_locations WHERE user_id = ?', [userId]);
  return getPrefs(userId);
}

async function pause(userId) {
  const existing = await get('SELECT * FROM sharing_preferences WHERE user_id = ?', [userId]);
  if (!existing) return getPrefs(userId);
  if (!existing.audience || existing.audience === 'none') {
    // Nothing meaningful to resume; behave like a normal stop.
    return setPrefs(userId, { isSharing: false, audience: 'none' });
  }
  await run(
    'UPDATE sharing_preferences SET is_sharing = 0, updated_at = ? WHERE user_id = ?',
    [nowIso(), userId]
  );
  await run('DELETE FROM live_locations WHERE user_id = ?', [userId]);
  return getPrefs(userId);
}

async function resume(userId, payload = {}) {
  const existing = await get('SELECT * FROM sharing_preferences WHERE user_id = ?', [userId]);
  const audience = payload.audience
    || (existing && existing.audience && existing.audience !== 'none' ? existing.audience : 'all_authenticated');
  const futureExpiry = existing && existing.expires_at && !isExpired(existing.expires_at)
    ? existing.expires_at
    : null;
  const body = { ...payload, isSharing: true, audience };
  if (futureExpiry && payload.expiresAt == null && payload.durationMinutes == null) {
    body.expiresAt = futureExpiry;
  }
  return setPrefs(userId, body);
}

async function upsertLive(userId, { latitude, longitude, accuracy } = {}) {
  const lat = validateLatitude(latitude);
  const lng = validateLongitude(longitude);
  const acc = validateAccuracy(accuracy);
  const prefs = await get('SELECT * FROM sharing_preferences WHERE user_id = ?', [userId]);
  if (!prefs || !prefs.is_sharing) {
    const paused = !!(prefs && prefs.audience && prefs.audience !== 'none');
    throw Object.assign(
      new Error(paused ? 'Sharing is paused' : 'Sharing not enabled'),
      { status: 403, code: paused ? 'PAUSED' : 'NOT_SHARING' }
    );
  }
  if (isExpired(prefs.expires_at)) {
    await setPrefs(userId, { isSharing: false, audience: 'none', expiresAt: null });
    throw Object.assign(new Error('Sharing expired'), { status: 403, code: 'EXPIRED' });
  }
  const now = nowIso(); // server-generated timestamp
  await run(
    `INSERT INTO live_locations(user_id, latitude, longitude, accuracy, recorded_at, expires_at)
     VALUES (?, ?, ?, ?, ?, ?) ON CONFLICT(user_id) DO UPDATE SET
     latitude=excluded.latitude, longitude=excluded.longitude, accuracy=excluded.accuracy,
     recorded_at=excluded.recorded_at, expires_at=excluded.expires_at`,
    [userId, lat, lng, acc, now, prefs.expires_at || null]
  );
  return get('SELECT * FROM live_locations WHERE user_id = ?', [userId]);
}

async function stop(userId) {
  return setPrefs(userId, { isSharing: false, audience: 'none', expiresAt: null });
}

function canView(viewer, _sharerRole, audience, selectedViewerIds) {
  if (!viewer) return false;
  const a = audience;
  if (a === 'all_authenticated' || a === 'campus' || a === 'students') {
    return ['student', 'teacher', 'admin'].includes(viewer.role);
  }
  if (a === 'teachers') return ['teacher', 'admin'].includes(viewer.role);
  if (a === 'selected') {
    return Array.isArray(selectedViewerIds)
      && selectedViewerIds.some((id) => Number(id) === Number(viewer.id));
  }
  return false;
}

async function selectedMembershipMap() {
  const rows = await all('SELECT user_id, viewer_id FROM location_audience_members');
  const map = new Map();
  for (const row of rows) {
    if (!map.has(row.user_id)) map.set(row.user_id, []);
    map.get(row.user_id).push(row.viewer_id);
  }
  return map;
}

async function listVisible(viewer) {
  await cleanupStale();
  const rows = await all(
    `SELECT l.*, u.display_name, r.name AS role, p.audience, p.expires_at AS pref_expires_at
     FROM live_locations l
     JOIN users u ON u.id = l.user_id
     JOIN roles r ON r.id = u.role_id
     JOIN sharing_preferences p ON p.user_id = l.user_id
     WHERE p.is_sharing = 1 AND u.is_active = 1 AND u.approval_status = 'approved'`
  );
  const selected = await selectedMembershipMap();
  const now = Date.now();
  return rows.filter((r) => {
    const exp = r.pref_expires_at || r.expires_at;
    return !isExpired(exp, now)
      && !isStale(r.recorded_at, now)
      && canView(viewer, r.role, r.audience, selected.get(r.user_id) || []);
  }).map((r) => ({
    userId: r.user_id,
    displayName: r.display_name,
    role: r.role,
    audience: r.audience,
    latitude: r.latitude,
    longitude: r.longitude,
    accuracy: r.accuracy,
    recordedAt: r.recorded_at,
    expiresAt: r.pref_expires_at || r.expires_at || null,
  }));
}

async function getStatus(userId) {
  const prefs = await getPrefs(userId);
  const location = await get('SELECT * FROM live_locations WHERE user_id = ?', [userId]);
  return {
    prefs,
    location: location && !isStale(location.recorded_at) ? location : null,
    staleAfterMs: STALE_AFTER_MS,
  };
}

async function listAudienceCandidates(userId) {
  return all(
    `SELECT u.id, u.display_name, u.email, r.name AS role
     FROM users u JOIN roles r ON r.id = u.role_id
     WHERE u.is_active = 1 AND u.approval_status = 'approved' AND u.id <> ?
     ORDER BY u.display_name, u.email`,
    [userId]
  );
}

module.exports = {
  getPrefs, setPrefs, pause, resume, upsertLive, stop, listVisible, canView,
  getStatus, cleanupStale, sweepStale, getSelectedViewerIds,
  listAudienceCandidates, STALE_AFTER_MS,
};

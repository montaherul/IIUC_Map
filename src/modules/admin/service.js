'use strict';
const fs = require('fs');
const crypto = require('crypto');
const bcrypt = require('bcrypt');
const { all, get, run } = require('../../db/sqlite');
const { nowIso } = require('../../utils/http');
const config = require('../../config/env');
const audit = require('../audit/service');
const settingsSvc = require('../settings/service');
const {
  asString, normalizeEmail, validatePassword, validateId, LIMITS, ValidationError,
} = require('../../utils/validation');

const ROLES = new Set(['admin', 'teacher', 'student']);
const STALE_AFTER_MS = 60 * 1000;

async function stats(io) {
  const now = nowIso();
  const staleCutoff = new Date(Date.now() - STALE_AFTER_MS).toISOString();
  const [users, activeUsers, pendingUsers, campus, markers, live, sharing, auditCount, categories, byRole] = await Promise.all([
    get('SELECT COUNT(*) AS n FROM users'),
    get('SELECT COUNT(*) AS n FROM users WHERE is_active=1'),
    get("SELECT COUNT(*) AS n FROM users WHERE approval_status='pending'"),
    get('SELECT COUNT(*) AS n FROM campus_locations WHERE is_active=1'),
    get('SELECT COUNT(*) AS n FROM markers WHERE is_active=1'),
    get('SELECT COUNT(*) AS n FROM live_locations WHERE recorded_at > ? AND (expires_at IS NULL OR expires_at > ?)', [staleCutoff, now]),
    get("SELECT COUNT(*) AS n FROM sharing_preferences WHERE is_sharing=1"),
    get('SELECT COUNT(*) AS n FROM audit_logs'),
    get('SELECT COUNT(*) AS n FROM categories WHERE is_active=1'),
    all(`SELECT r.name AS role, COUNT(u.id) AS count FROM roles r LEFT JOIN users u ON u.role_id=r.id GROUP BY r.id, r.name ORDER BY r.name`),
  ]);
  const socketClients = io
    ? (io.engine && Number.isFinite(io.engine.clientsCount) ? io.engine.clientsCount : (io.sockets && io.sockets.sockets ? io.sockets.sockets.size : 0))
    : 0;
  return {
    users: users.n,
    activeUsers: activeUsers.n,
    pendingUsers: pendingUsers.n,
    campusLocations: campus.n,
    markers: markers.n,
    liveSharing: live.n,
    sharingEnabled: sharing.n,
    auditLogs: auditCount.n,
    categories: categories.n,
    usersByRole: byRole,
    socketClients,
    generatedAt: now,
  };
}

async function activeAdminCount(excludeUserId = null) {
  const row = excludeUserId == null
    ? await get(`SELECT COUNT(*) AS n FROM users u JOIN roles r ON r.id=u.role_id WHERE r.name='admin' AND u.is_active=1`)
    : await get(`SELECT COUNT(*) AS n FROM users u JOIN roles r ON r.id=u.role_id WHERE r.name='admin' AND u.is_active=1 AND u.id <> ?`, [excludeUserId]);
  return Number(row && row.n || 0);
}

async function assertNotLastAdmin(targetUserId, action) {
  const target = await get(`SELECT u.id, u.is_active, r.name AS role FROM users u JOIN roles r ON r.id=u.role_id WHERE u.id=?`, [targetUserId]);
  if (!target || target.role !== 'admin' || !target.is_active) return target;
  if (await activeAdminCount(targetUserId) < 1) {
    return { forbidden: true, message: `Cannot ${action} the last active admin` };
  }
  return target;
}

async function listUsers({ q, role, active, status, limit = 200, offset = 0 } = {}) {
  const where = [];
  const params = [];
  if (q) {
    const qs = asString(q, 'q', { max: 200 });
    if (qs) {
      where.push('(u.email LIKE ? OR u.display_name LIKE ?)');
      params.push(`%${qs}%`, `%${qs}%`);
    }
  }
  if (role) { where.push('r.name = ?'); params.push(String(role)); }
  if (active === '0' || active === 0 || active === false) where.push('u.is_active = 0');
  else if (active === '1' || active === 1 || active === true) where.push('u.is_active = 1');
  if (status) { where.push('u.approval_status = ?'); params.push(String(status)); }

  const lim = Math.min(Math.max(Number(limit) || 200, 1), 500);
  const off = Math.max(Number(offset) || 0, 0);
  const whereSql = where.length ? `WHERE ${where.join(' AND ')}` : '';
  const totalRow = await get(
    `SELECT COUNT(*) AS n FROM users u JOIN roles r ON r.id=u.role_id ${whereSql}`,
    params
  );
  const items = await all(
    `SELECT u.id, u.email, u.display_name, u.is_active, u.approval_status,
            u.approved_at, u.approved_by, u.rejection_reason,
            u.created_at, u.updated_at, r.name AS role
     FROM users u JOIN roles r ON r.id=u.role_id
     ${whereSql}
     ORDER BY u.created_at DESC LIMIT ? OFFSET ?`,
    [...params, lim, off]
  );
  return { items, total: Number(totalRow.n), limit: lim, offset: off };
}

async function getUser(id) {
  return get(
    `SELECT u.id, u.email, u.display_name, u.is_active, u.approval_status,
            u.approved_at, u.approved_by, u.rejection_reason,
            u.created_at, u.updated_at, r.name AS role
     FROM users u JOIN roles r ON r.id=u.role_id WHERE u.id=?`,
    [validateId(id)]
  );
}

async function createUser({ email, password, displayName, display_name, role } = {}, actorId) {
  try {
    const normalizedEmail = normalizeEmail(email);
    const name = asString(displayName || display_name, 'displayName', { required: true, max: LIMITS.displayName });
    const roleName = String(role || 'student').trim().toLowerCase();
    if (!ROLES.has(roleName)) throw new ValidationError('Role must be admin, teacher or student');
    validatePassword(password);
    const existing = await get('SELECT id FROM users WHERE lower(email)=?', [normalizedEmail]);
    if (existing) return { conflict: true, message: 'A user with that email already exists' };
    const roleRow = await get('SELECT id FROM roles WHERE name=?', [roleName]);
    if (!roleRow) throw new ValidationError('Role unavailable');
    const now = nowIso();
    const hash = await bcrypt.hash(password, 12);
    const result = await run(
      `INSERT INTO users(email, password_hash, display_name, role_id, is_active, approval_status, approved_at, approved_by, created_at, updated_at)
       VALUES (?, ?, ?, ?, 1, 'approved', ?, ?, ?, ?)`,
      [normalizedEmail, hash, name, roleRow.id, now, actorId == null ? null : Number(actorId), now, now]
    );
    await run('INSERT OR IGNORE INTO sharing_preferences(user_id, is_sharing, audience, updated_at) VALUES (?, 0, \'none\', ?)', [result.lastID, now]);
    await audit.log(actorId, 'user.create', 'user', result.lastID, { role: roleName });
    return { item: await getUser(result.lastID) };
  } catch (e) {
    if (e instanceof ValidationError) return { validation: true, message: e.message };
    throw e;
  }
}

async function updateUserDetails(id, { displayName, display_name, email } = {}, actorId) {
  try {
    const uid = validateId(id);
    const current = await getUser(uid);
    if (!current) return { notFound: true };
    const name = displayName !== undefined || display_name !== undefined
      ? asString(displayName !== undefined ? displayName : display_name, 'displayName', { required: true, max: LIMITS.displayName })
      : current.display_name;
    const normalizedEmail = email !== undefined ? normalizeEmail(email) : current.email;
    const duplicate = await get('SELECT id FROM users WHERE lower(email)=? AND id<>?', [normalizedEmail, uid]);
    if (duplicate) return { conflict: true, message: 'A user with that email already exists' };
    await run(
      'UPDATE users SET email=?, display_name=?, updated_at=? WHERE id=?',
      [normalizedEmail, name, nowIso(), uid]
    );
    await audit.log(actorId, 'user.update', 'user', uid, { fields: ['email', 'display_name'] });
    return { item: await getUser(uid) };
  } catch (e) {
    if (e instanceof ValidationError) return { validation: true, message: e.message };
    throw e;
  }
}

async function resetUserPassword(id, actorId) {
  const uid = validateId(id);
  const target = await get('SELECT id FROM users WHERE id=?', [uid]);
  if (!target) return { notFound: true };
  const tempPassword = crypto.randomBytes(9).toString('base64url');
  const hash = await bcrypt.hash(tempPassword, 12);
  await run('UPDATE users SET password_hash=?, updated_at=? WHERE id=?', [hash, nowIso(), uid]);
  await audit.log(actorId, 'user.password_reset', 'user', uid, null);
  return { item: await getUser(uid), tempPassword };
}

async function approveUser(id, actorId) {
  const uid = validateId(id);
  const target = await get('SELECT id FROM users WHERE id=?', [uid]);
  if (!target) return { notFound: true };
  const now = nowIso();
  await run(
    `UPDATE users SET is_active=1, approval_status='approved', approved_at=?, approved_by=?,
       rejection_reason=NULL, updated_at=? WHERE id=?`,
    [now, actorId == null ? null : Number(actorId), now, uid]
  );
  await audit.log(actorId, 'user.approve', 'user', uid, null);
  return { item: await getUser(uid) };
}

async function rejectUser(id, reason, actorId) {
  const uid = validateId(id);
  const target = await get('SELECT id, is_active, approval_status FROM users WHERE id=?', [uid]);
  if (!target) return { notFound: true };
  if (Number(uid) === Number(actorId)) return { forbidden: true, message: 'Cannot reject own account' };
  const guard = await assertNotLastAdmin(uid, 'reject');
  if (guard && guard.forbidden) return guard;
  const note = reason == null || reason === ''
    ? null
    : asString(reason, 'reason', { required: true, max: LIMITS.reason });
  const now = nowIso();
  await run(
    `UPDATE users SET is_active=0, approval_status='rejected', rejection_reason=?, updated_at=? WHERE id=?`,
    [note, now, uid]
  );
  await run('DELETE FROM live_locations WHERE user_id=?', [uid]);
  await run(`UPDATE sharing_preferences SET is_sharing=0, audience='none', expires_at=NULL, updated_at=? WHERE user_id=?`, [now, uid]);
  await audit.log(actorId, 'user.reject', 'user', uid, { reason: note });
  return { item: await getUser(uid) };
}

async function setUserActive(id, active, actorId) {
  const uid = validateId(id);
  const target = await get(`SELECT u.id, u.is_active, u.approval_status, r.name AS role FROM users u JOIN roles r ON r.id=u.role_id WHERE u.id=?`, [uid]);
  if (!target) return { notFound: true };
  if (!active) {
    if (Number(uid) === Number(actorId)) return { forbidden: true, message: 'Cannot disable own account' };
    const guard = await assertNotLastAdmin(uid, 'deactivate');
    if (guard && guard.forbidden) return guard;
  }
  const now = nowIso();
  if (active) {
    await run(
      `UPDATE users SET is_active=1, approval_status='approved',
         approved_at=COALESCE(approved_at, ?), approved_by=COALESCE(approved_by, ?),
         rejection_reason=NULL, updated_at=? WHERE id=?`,
      [now, actorId == null ? null : Number(actorId), now, uid]
    );
  } else {
    await run('UPDATE users SET is_active=0, updated_at=? WHERE id=?', [now, uid]);
  }
  if (!active) {
    await run('DELETE FROM live_locations WHERE user_id=?', [uid]);
    await run(`UPDATE sharing_preferences SET is_sharing=0, audience='none', expires_at=NULL, updated_at=? WHERE user_id=?`, [now, uid]);
  }
  await audit.log(actorId, active ? 'user.enable' : 'user.disable', 'user', uid, { previousActive: !!target.is_active });
  return { item: await getUser(uid) };
}

// Hard delete (DELETE /users/:id). Deactivate stays available via PATCH
// isActive=false; DELETE removes the account row with dependent cleanup:
// the user's markers are removed, campus/audit creator references are
// nulled, sharing/audience rows are deleted. Own-account and last-admin
// deletions are refused.
async function deleteUser(id, actorId) {
  const uid = validateId(id);
  const target = await get('SELECT id FROM users WHERE id=?', [uid]);
  if (!target) return { notFound: true };
  if (Number(uid) === Number(actorId)) return { forbidden: true, message: 'Cannot delete own account' };
  const guard = await assertNotLastAdmin(uid, 'delete');
  if (guard && guard.forbidden) return guard;
  await run('DELETE FROM markers WHERE created_by=?', [uid]);
  await run("DELETE FROM campus_aliases WHERE entity_type='marker' AND entity_id=?", [uid]).catch(() => {});
  await run('UPDATE campus_locations SET created_by=NULL WHERE created_by=?', [uid]);
  await run('UPDATE audit_logs SET actor_user_id=NULL WHERE actor_user_id=?', [uid]);
  await run('UPDATE users SET approved_by=NULL WHERE approved_by=?', [uid]).catch(() => {});
  await run('UPDATE campus_locations SET verified_by=NULL, updated_by=NULL WHERE verified_by=? OR updated_by=?', [uid, uid]).catch(() => {});
  await run('UPDATE categories SET updated_by=NULL WHERE updated_by=?', [uid]).catch(() => {});
  await run('DELETE FROM location_audience_members WHERE user_id=? OR viewer_id=?', [uid, uid]).catch(() => {});
  await run('DELETE FROM live_locations WHERE user_id=?', [uid]);
  await run('DELETE FROM sharing_preferences WHERE user_id=?', [uid]);
  await run('DELETE FROM users WHERE id=?', [uid]);
  await audit.log(actorId, 'user.delete', 'user', uid, { deletedUserId: uid });
  return { deleted: true };
}

async function setUserRole(id, roleName, actorId) {
  const uid = validateId(id);
  const target = await getUser(uid);
  if (!target) return { notFound: true };
  const role = await get('SELECT id, name FROM roles WHERE name=?', [String(roleName || '').trim().toLowerCase()]);
  if (!role) return { validation: true, message: 'Unknown role' };
  if (target.role === 'admin' && role.name !== 'admin') {
    if (Number(uid) === Number(actorId)) return { forbidden: true, message: 'Cannot demote own admin account' };
    const guard = await assertNotLastAdmin(uid, 'demote');
    if (guard && guard.forbidden) return guard;
  }
  await run('UPDATE users SET role_id=?, updated_at=? WHERE id=?', [role.id, nowIso(), uid]);
  await audit.log(actorId, 'user.role_change', 'user', uid, { from: target.role, to: role.name });
  return { item: await getUser(uid) };
}

async function listCampus({ q, categoryId, active, verifiedOnly, limit = 200, offset = 0 } = {}) {
  const where = []; const params = [];
  if (active === 'all') { /* no filter */ }
  else if (active === '0' || active === 0 || active === false) where.push('c.is_active = 0');
  else where.push('c.is_active = 1');
  if (q) { const qs = asString(q, 'q', { max: 200 }); if (qs) { where.push('(c.name LIKE ? OR c.description LIKE ?)'); params.push(`%${qs}%`, `%${qs}%`); } }
  if (categoryId) { where.push('c.category_id = ?'); params.push(validateId(categoryId, 'categoryId')); }
  if (verifiedOnly) where.push('c.is_verified = 1');
  params.push(Math.min(Math.max(Number(limit) || 200, 1), 500), Math.max(Number(offset) || 0, 0));
  return all(
    `SELECT c.*, cat.name AS category_name, u.display_name AS created_by_name
     FROM campus_locations c
     LEFT JOIN categories cat ON cat.id = c.category_id
     LEFT JOIN users u ON u.id = c.created_by
     ${where.length ? `WHERE ${where.join(' AND ')}` : ''}
     ORDER BY c.updated_at DESC, c.name LIMIT ? OFFSET ?`,
    params
  );
}

const campusSvc = require('../campus/service');
async function saveCampus(id, data, actorId) {
  try {
    if (id) {
      const item = await campusSvc.update(id, data || {});
      if (!item) return { notFound: true };
      await audit.log(actorId, 'campus.update', 'campus_location', item.id, { name: item.name });
      return { item };
    }
    const item = await campusSvc.create(data || {}, actorId);
    await audit.log(actorId, 'campus.create', 'campus_location', item.id, { name: item.name });
    return { item };
  } catch (e) {
    if (e && (e.code === 'VALIDATION' || e.status === 400)) return { validation: true, message: e.message };
    throw e;
  }
}
async function removeCampus(id, actorId) {
  const item = await campusSvc.getById(id);
  if (!item) return { notFound: true };
  await campusSvc.remove(id);
  await audit.log(actorId, 'campus.remove', 'campus_location', validateId(id), { name: item.name });
  return { deleted: true };
}

const categorySvc = require('../categories/service');
async function listCategories({ kind, active } = {}) { return categorySvc.list(kind, { includeInactive: active === 'all' || active === '0' || active === 0 || active === false }); }
async function saveCategory(id, data, actorId) {
  try {
    if (id) {
      const item = await categorySvc.update(id, data || {});
      if (!item) return { notFound: true };
      await audit.log(actorId, 'category.update', 'category', item.id, { name: item.name, kind: item.kind });
      return { item };
    }
    const item = await categorySvc.create(data || {});
    await audit.log(actorId, 'category.create', 'category', item.id, { name: item.name, kind: item.kind });
    return { item };
  } catch (e) {
    if (e && e.status === 409) return { conflict: true, message: e.message };
    if (e && (e.code === 'VALIDATION' || e.status === 400)) return { validation: true, message: e.message };
    throw e;
  }
}
async function removeCategory(id, actorId) {
  try {
    const cur = await categorySvc.getById(id);
    if (!cur) return { notFound: true };
    await categorySvc.remove(id);
    await audit.log(actorId, 'category.remove', 'category', cur.id, { name: cur.name, kind: cur.kind });
    return { deleted: true };
  } catch (e) {
    if (e && e.status === 409) return { conflict: true, message: e.message };
    throw e;
  }
}

const markerSvc = require('../markers/service');
async function listMarkers({ q, categoryId, active, limit = 200, offset = 0 } = {}) {
  const where = [];
  const params = [];
  if (active === '0' || active === 0 || active === false) where.push('m.is_active = 0');
  else if (active === 'all') { /* no filter */ }
  else where.push('m.is_active = 1');
  if (q) { where.push('(m.title LIKE ? OR m.description LIKE ?)'); params.push(`%${q}%`, `%${q}%`); }
  if (categoryId) { where.push('m.category_id = ?'); params.push(Number(categoryId)); }
  const lim = Math.min(Math.max(Number(limit) || 200, 1), 500);
  const off = Math.max(Number(offset) || 0, 0);
  const whereSql = where.length ? `WHERE ${where.join(' AND ')}` : '';
  const totalRow = await get(`SELECT COUNT(*) AS n FROM markers m ${whereSql}`, params);
  const items = await all(
    `SELECT m.*, cat.name AS category_name, u.display_name AS owner_name
     FROM markers m
     LEFT JOIN categories cat ON cat.id = m.category_id
     JOIN users u ON u.id = m.created_by
     ${whereSql}
     ORDER BY m.updated_at DESC LIMIT ? OFFSET ?`,
    [...params, lim, off]
  );
  return { items, total: Number(totalRow.n), limit: lim, offset: off };
}

async function getMarker(id) {
  return get(
    `SELECT m.*, cat.name AS category_name, u.display_name AS owner_name
     FROM markers m
     LEFT JOIN categories cat ON cat.id = m.category_id
     JOIN users u ON u.id = m.created_by
     WHERE m.id=?`,
    [validateId(id, 'markerId')]
  );
}

async function updateMarker(id, data, actorId) {
  const uid = validateId(id, 'markerId');
  const current = await getMarker(uid);
  if (!current) return { notFound: true };
  const lat = data.latitude == null ? current.latitude : Number(data.latitude);
  const lng = data.longitude == null ? current.longitude : Number(data.longitude);
  if (!Number.isFinite(lat) || !Number.isFinite(lng) || lat < -90 || lat > 90 || lng < -180 || lng > 180) {
    return { validation: true, message: 'Invalid coordinates' };
  }
  const title = data.title == null
    ? current.title
    : asString(data.title, 'title', { required: true, max: LIMITS.title });
  const active = data.isActive == null ? current.is_active : (data.isActive ? 1 : 0);
  await run(
    `UPDATE markers SET title=?, description=?, latitude=?, longitude=?, category_id=?, is_active=?, updated_at=? WHERE id=?`,
    [title, data.description === undefined ? current.description : data.description,
      lat, lng, data.categoryId === undefined ? current.category_id : data.categoryId,
      active, nowIso(), uid]
  );
  await audit.log(actorId, active ? 'marker.update' : 'marker.disable', 'marker', uid, { title });
  return { item: await getMarker(uid) };
}

async function deactivateMarker(id, actorId, reactivate = false) {
  const uid = validateId(id, 'markerId');
  const current = await getMarker(uid);
  if (!current) return { notFound: true };
  await run('UPDATE markers SET is_active=?, updated_at=? WHERE id=?', [reactivate ? 1 : 0, nowIso(), uid]);
  if (!reactivate) await run('UPDATE campus_aliases SET is_active=0 WHERE entity_type=? AND entity_id=?', ['marker', uid]);
  await audit.log(actorId, reactivate ? 'marker.enable' : 'marker.disable', 'marker', uid, { title: current.title });
  return { item: await getMarker(uid) };
}

async function markMarkerActive(id, active, actorId) {
  return deactivateMarker(id, actorId, !!active);
}

async function locationAggregate() {
  const now = nowIso();
  const cutoff = new Date(Date.now() - STALE_AFTER_MS).toISOString();
  const [totalUsers, activeUsers, sharingUsers, livePoints, stalePoints, expiredPoints, byAudience, byRole] = await Promise.all([
    get('SELECT COUNT(*) AS n FROM users'),
    get('SELECT COUNT(*) AS n FROM users WHERE is_active=1'),
    get('SELECT COUNT(*) AS n FROM sharing_preferences WHERE is_sharing=1'),
    get('SELECT COUNT(*) AS n FROM live_locations'),
    get('SELECT COUNT(*) AS n FROM live_locations WHERE recorded_at <= ?', [cutoff]),
    get('SELECT COUNT(*) AS n FROM live_locations WHERE expires_at IS NOT NULL AND expires_at <= ?', [now]),
    all('SELECT audience, COUNT(*) AS count FROM sharing_preferences WHERE is_sharing=1 GROUP BY audience ORDER BY audience'),
    all(`SELECT r.name AS role, COUNT(l.user_id) AS count FROM live_locations l
         JOIN users u ON u.id=l.user_id JOIN roles r ON r.id=u.role_id GROUP BY r.id, r.name ORDER BY r.name`),
  ]);
  return {
    totalUsers: totalUsers.n,
    activeUsers: activeUsers.n,
    sharingUsers: sharingUsers.n,
    notSharingUsers: Math.max(0, totalUsers.n - sharingUsers.n),
    livePoints: livePoints.n,
    stalePoints: stalePoints.n,
    expiredPoints: expiredPoints.n,
    byAudience,
    byRole,
    staleAfterMs: STALE_AFTER_MS,
    generatedAt: now,
  };
}

async function locationLookup(userId, reason, actorId) {
  let uid;
  try { uid = validateId(userId, 'userId'); }
  catch (e) { return { validation: true, message: e.message }; }
  const note = reason == null ? '' : String(reason).trim();
  if (!note) return { validation: true, message: 'reason is required' };
  if (note.length > LIMITS.reason) return { validation: true, message: 'reason is too long' };
  const user = await getUser(uid);
  if (!user) return { notFound: true };
  const prefs = await get('SELECT * FROM sharing_preferences WHERE user_id=?', [uid]);
  const loc = await get('SELECT * FROM live_locations WHERE user_id=?', [uid]);
  await audit.log(actorId, 'location.admin_lookup', 'user', uid, { reason: note });
  return {
    item: {
      user: {
        id: user.id, email: user.email, display_name: user.display_name,
        role: user.role, is_active: !!user.is_active,
      },
      prefs: prefs || null,
      location: loc ? {
        latitude: loc.latitude, longitude: loc.longitude, accuracy: loc.accuracy,
        recorded_at: loc.recorded_at, expires_at: loc.expires_at,
      } : null,
      lookedUpAt: nowIso(),
    },
  };
}

async function listSettings() { return settingsSvc.allSettings(); }
async function getSetting(key) { return settingsSvc.getOne(key); }
async function setSetting(key, value, actorId) {
  const k = asString(key, 'key', { required: true, max: 120 });
  const stored = value != null && typeof value === 'object' ? JSON.stringify(value) : value;
  const result = await settingsSvc.setOne(k, stored, actorId);
  await audit.log(actorId, 'setting.update', 'setting', k, null);
  return { setting: { key: k, value: result } };
}

async function systemHealth(io) {
  const started = Date.now();
  let dbStatus = 'up';
  let latencyMs = null;
  try {
    await get('SELECT 1 AS ok');
    latencyMs = Date.now() - started;
  } catch (_) {
    dbStatus = 'down';
  }
  let dbSize = 0;
  try { dbSize = fs.statSync(config.databasePath).size; } catch (_) { /* optional */ }
  let version = '0.1.0';
  try { version = require('../../../package.json').version; } catch (_) { /* optional */ }
  const socketClients = io
    ? (io.engine && Number.isFinite(io.engine.clientsCount) ? io.engine.clientsCount : (io.sockets && io.sockets.sockets ? io.sockets.sockets.size : 0))
    : 0;
  return {
    status: dbStatus === 'up' ? 'ok' : 'degraded',
    db: { status: dbStatus, latencyMs },
    socket: { status: io ? 'up' : 'down', clients: socketClients },
    uptimeSeconds: Math.floor(process.uptime()),
    version,
    lastBackup: null,
    checkedAt: nowIso(),
    memory: {
      rssMb: Math.round(process.memoryUsage().rss / 1024 / 1024),
      heapUsedMb: Math.round(process.memoryUsage().heapUsed / 1024 / 1024),
    },
    databaseSizeBytes: dbSize,
  };
}

async function listAudit(query) { return audit.list(query); }

module.exports = {
  stats, listUsers, getUser, createUser, updateUserDetails, resetUserPassword,
  approveUser, rejectUser, setUserActive, setUserRole, deleteUser,
  listCampus, saveCampus, removeCampus,
  listCategories, saveCategory, removeCategory,
  listMarkers, getMarker, updateMarker, deactivateMarker, markMarkerActive,
  locationAggregate, locationLookup,
  listSettings, getSetting, setSetting, systemHealth,
  listAudit, activeAdminCount,
};

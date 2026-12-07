'use strict';
const { get } = require('../db/sqlite');
const locService = require('../modules/locations/service');
const markerService = require('../modules/markers/service');
const {
  userRoom, audienceRoom, emitLocationUpdate, emitLocationRemoved,
} = require('../modules/locations/delivery');
const {
  validateLatitude, validateLongitude, validateAccuracy, validateId, assertAuthenticated,
} = require('../utils/validation');

const UPDATE_THROTTLE_MS = 1000;

function roomFor(audience) { return audienceRoom(audience); }
function markerRoom(markerId) { return `marker:${Number(markerId)}`; }

function canJoinAudience(user, audience) {
  if (!user) return false;
  if (audience === 'all_authenticated' || audience === 'campus') return true;
  if (audience === 'students') return ['student', 'teacher', 'admin'].includes(user.role);
  if (audience === 'teachers') return ['teacher', 'admin'].includes(user.role);
  return false;
}

async function freshActiveUser(user) {
  if (!user) return null;
  return get(
    `SELECT u.id, u.email, u.display_name, u.is_active, u.approval_status, r.name AS role
     FROM users u JOIN roles r ON r.id = u.role_id WHERE u.id = ?`,
    [user.id]
  );
}

function registerSockets(io, sessionMiddleware) {
  io.use((socket, next) => sessionMiddleware(socket.request, {}, next));

  io.use((socket, next) => {
    const user = socket.request.session && socket.request.session.user;
    if (!user) return next(new Error('UNAUTHORIZED'));
    socket.user = user;
    next();
  });

  io.on('connection', (socket) => {
    try { assertAuthenticated(socket.user); } catch { socket.disconnect(true); return; }

    let lastUpdateAt = 0;

    // Re-check the database on every connection so a disabled/pending account
    // cannot keep using an old session id.
    freshActiveUser(socket.user).then(async (row) => {
      if (!row || !row.is_active || (row.approval_status || 'approved') !== 'approved') {
        emitLocationRemoved(io, socket.user.id, 'account_inactive');
        socket.disconnect(true);
        return;
      }
      socket.user = {
        id: row.id,
        email: row.email,
        display_name: row.display_name,
        role: row.role,
        is_active: !!row.is_active,
        approval_status: row.approval_status,
      };
      socket.join(roomFor('all_authenticated'));
      socket.join(roomFor('campus'));
      socket.join(userRoom(row.id));
      if (['student', 'teacher', 'admin'].includes(row.role)) socket.join(roomFor('students'));
      if (['teacher', 'admin'].includes(row.role)) socket.join(roomFor('teachers'));
      if (row.role === 'admin') socket.join('admin');
      try { socket.emit('location:snapshot', await locService.listVisible(socket.user)); } catch { /* optional */ }
    }).catch(() => socket.disconnect(true));

    socket.on('snapshot:request', async (_payload, ack) => {
      try { if (ack) ack({ ok: true, items: await locService.listVisible(socket.user) }); }
      catch (e) { if (ack) ack({ ok: false, error: e.message }); }
    });

    socket.on('location:status', async (_payload, ack) => {
      try {
        const prefs = await locService.getPrefs(socket.user.id);
        const live = await get('SELECT * FROM live_locations WHERE user_id = ?', [socket.user.id]);
        const now = Date.now();
        const sharing = !!(prefs && prefs.is_sharing && live && (!live.expires_at || Date.parse(live.expires_at) > now));
        if (ack) ack({
          ok: true,
          sharing,
          paused: !!(prefs && !prefs.is_sharing && prefs.audience !== 'none'),
          audience: prefs ? prefs.audience : 'none',
          selectedUserIds: prefs ? prefs.selectedUserIds || [] : [],
          location: live ? {
            latitude: live.latitude, longitude: live.longitude, accuracy: live.accuracy,
            recordedAt: live.recorded_at, expiresAt: live.expires_at,
          } : null,
        });
      } catch (e) { if (ack) ack({ ok: false, error: e.message }); }
    });

    socket.on('location:update', async (payload, ack) => {
      try {
        const lat = validateLatitude(payload && payload.latitude);
        const lng = validateLongitude(payload && payload.longitude);
        const accuracy = validateAccuracy(payload && payload.accuracy);

        const now = Date.now();
        if (now - lastUpdateAt < UPDATE_THROTTLE_MS) {
          if (ack) ack({ ok: true, throttled: true });
          return;
        }

        const loc = await locService.upsertLive(socket.user.id, { latitude: lat, longitude: lng, accuracy });
        lastUpdateAt = now;
        const prefs = await locService.getPrefs(socket.user.id);
        // Delivery target comes from persisted prefs, never from the payload.
        await emitLocationUpdate(io, socket.user, loc, prefs);
        if (ack) ack({ ok: true });
      } catch (e) {
        if (e.code === 'EXPIRED' || e.code === 'NOT_SHARING' || e.code === 'PAUSED') {
          emitLocationRemoved(io, socket.user.id, String(e.code).toLowerCase());
        }
        if (ack) ack({ ok: false, error: e.message, code: e.code || 'ERROR' });
      }
    });

    socket.on('location:pause', async (_payload, ack) => {
      try {
        const prefs = await locService.pause(socket.user.id);
        emitLocationRemoved(io, socket.user.id, 'paused');
        if (ack) ack({ ok: true, prefs });
      } catch (e) { if (ack) ack({ ok: false, error: e.message }); }
    });

    socket.on('location:resume', async (payload, ack) => {
      try {
        const prefs = await locService.resume(socket.user.id, payload || {});
        if (ack) ack({ ok: true, prefs });
      } catch (e) { if (ack) ack({ ok: false, error: e.message, code: e.code || 'ERROR' }); }
    });

    socket.on('location:stop', async (_payload, ack) => {
      try {
        await locService.stop(socket.user.id);
        lastUpdateAt = 0;
        emitLocationRemoved(io, socket.user.id, 'stopped');
        if (ack) ack({ ok: true });
      } catch (e) { if (ack) ack({ ok: false, error: e.message }); }
    });

    socket.on('marker:join', async ({ markerId } = {}, ack) => {
      try {
        const id = validateId(markerId, 'markerId');
        if (!(await markerService.getById(id))) throw new Error('Marker not found');
        socket.join(markerRoom(id));
        if (ack) ack({ ok: true });
      } catch (e) { if (ack) ack({ ok: false, error: e.message }); }
    });

    socket.on('marker:leave', async ({ markerId } = {}, ack) => {
      try { socket.leave(markerRoom(validateId(markerId, 'markerId'))); if (ack) ack({ ok: true }); }
      catch (e) { if (ack) ack({ ok: false, error: e.message }); }
    });
  });
}

module.exports = { registerSockets, roomFor, markerRoom, canJoinAudience };

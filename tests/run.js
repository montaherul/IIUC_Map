'use strict';
const fs = require('fs');
const path = require('path');
const os = require('os');
const http = require('http');
const assert = require('assert');
const session = require('express-session');

const root = path.resolve(__dirname, '..');
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'iiuc-map-test-'));
process.env.NODE_ENV = 'test';
process.env.DATABASE_PATH = path.join(tmp, 'app.db');
process.env.SESSION_DB_PATH = path.join(tmp, 'sessions.db');
process.env.SESSION_SECRET = 'test-secret';
process.env.PORT = '0';
process.env.HOST = '127.0.0.1';
process.env.CORS_ORIGIN = 'http://localhost:3000';
process.env.REGISTRATION_ENABLED = '1';
process.env.APP_NAME = 'IIUC Live Campus Map Test';

const { migrate } = require(path.join(root, 'src/db/migrate'));
const { run, get, db } = require(path.join(root, 'src/db/sqlite'));
const { createServerApp } = require(path.join(root, 'src/server'));

const results = [];
async function test(name, fn) {
  try {
    await fn();
    results.push({ name, ok: true });
    console.log('ok -', name);
  } catch (e) {
    results.push({ name, ok: false, error: e });
    console.error('not ok -', name);
    console.error(e && e.stack ? e.stack : e);
  }
}

function jsonReq(port, method, p, body, cookie) {
  return new Promise((resolve, reject) => {
    const data = body ? JSON.stringify(body) : null;
    const headers = { 'Content-Type': 'application/json', 'X-Requested-With': 'fetch', 'Accept': 'application/json' };
    if (cookie) headers.Cookie = cookie;
    if (data) headers['Content-Length'] = Buffer.byteLength(data);
    const req = http.request({ hostname: '127.0.0.1', port, path: p, method, headers }, (res) => {
      let buf = '';
      res.on('data', (c) => (buf += c));
      res.on('end', () => {
        const set = res.headers['set-cookie'];
        let parsed = buf;
        try { parsed = buf ? JSON.parse(buf) : null; } catch {}
        resolve({ status: res.statusCode, headers: res.headers, body: parsed, cookie: Array.isArray(set) ? set.map((s) => s.split(';')[0]).join('; ') : set ? set.split(';')[0] : null });
      });
    });
    req.on('error', reject);
    if (data) req.write(data);
    req.end();
  });
}

async function seedUser({ email, password = 'Password123!', display_name = 'User', role = 'student', is_active = 1 }) {
  const bcrypt = require('bcrypt');
  const roleRow = await get('SELECT id FROM roles WHERE name=?', [role]);
  const hash = await bcrypt.hash(password, 10);
  const now = new Date().toISOString();
  const r = await run('INSERT INTO users(email,password_hash,display_name,role_id,is_active,created_at,updated_at) VALUES (?,?,?,?,?,?,?)', [email.toLowerCase(), hash, display_name, roleRow.id, is_active ? 1 : 0, now, now]);
  await run('INSERT INTO sharing_preferences(user_id,is_sharing,audience,updated_at) VALUES (?,0,\'none\',?)', [r.lastID, now]);
  return r.lastID;
}

async function loginAs(port, email, password) {
  const r = await jsonReq(port, 'POST', '/api/v1/auth/login', { email, password });
  assert.strictEqual(r.status, 200, `login failed ${email}: ${JSON.stringify(r.body)}`);
  assert.ok(r.cookie, 'login cookie missing');
  return r.cookie;
}

(async () => {
  await migrate();
  const { server } = createServerApp({ sessionStore: new session.MemoryStore() });
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  const port = server.address().port;

  await seedUser({ email: 'admin@iiuc.test', display_name: 'Admin', role: 'admin' });
  await seedUser({ email: 'teacher@iiuc.test', display_name: 'Teacher', role: 'teacher' });
  await seedUser({ email: 'student@iiuc.test', display_name: 'Student', role: 'student' });

  await test('health endpoint works', async () => {
    const r = await jsonReq(port, 'GET', '/api/v1/health');
    assert.strictEqual(r.status, 200);
    assert.ok(r.body && r.body.ok);
  });

  await test('public config exposes compliant tile providers and Referer policy', async () => {
    const r = await jsonReq(port, 'GET', '/api/v1/config/public');
    assert.strictEqual(r.status, 200);
    assert.strictEqual(r.headers['referrer-policy'], 'strict-origin-when-cross-origin');
    const tiles = r.body.data.tiles;
    assert.ok(tiles, 'tiles config missing');
    assert.ok(Array.isArray(tiles.providers) && tiles.providers.length >= 2, 'expected built-in providers');
    const osm = tiles.providers.find((p) => p.id === 'osm-standard');
    assert.ok(osm, 'osm-standard provider missing');
    assert.strictEqual(osm.urlTemplate, 'https://tile.openstreetmap.org/{z}/{x}/{y}.png');
    assert.ok(/OpenStreetMap/.test(osm.attribution), 'visible OSM attribution missing');
    assert.ok(!/\{s\}/.test(osm.urlTemplate), 'legacy {s} token should not be used');
  });

  await test('map explorer: config, GeoJSON, and search endpoints are public', async () => {
    const cfg = await jsonReq(port, 'GET', '/api/v1/map/config');
    assert.strictEqual(cfg.status, 200);
    assert.ok(Array.isArray(cfg.body.data.map.center), 'map center missing');
    assert.ok(Array.isArray(cfg.body.data.map.bounds), 'map bounds missing');
    assert.ok(cfg.body.data.tiles.providers.length >= 2, 'tile providers missing');

    const geo = await jsonReq(port, 'GET', '/api/v1/map/geojson');
    assert.strictEqual(geo.status, 200);
    assert.strictEqual(geo.body.data.geojson.type, 'FeatureCollection');
    assert.ok(geo.body.data.geojson.features.length >= 150, 'campus features missing');
    assert.ok(geo.body.data.metadata.counts.buildings > 0, 'building count missing');
    assert.strictEqual(geo.body.data.metadata.heightMode, 'estimated');

    const search = await jsonReq(port, 'GET', '/api/v1/map/search?q=library');
    assert.strictEqual(search.status, 200);
    assert.ok(search.body.data.items.some((item) => /library/i.test(item.name)), 'library search result missing');

    const page = await jsonReq(port, 'GET', '/map3d');
    assert.strictEqual(page.status, 200);
    assert.ok(String(page.body).includes('id="map3d"'), '3D map page did not render');
  });

  await test('auth login success and /me', async () => {
    const cookie = await loginAs(port, 'student@iiuc.test', 'Password123!');
    const me = await jsonReq(port, 'GET', '/api/v1/auth/me', null, cookie);
    assert.strictEqual(me.status, 200);
    assert.strictEqual(me.body.data.user.role, 'student');
  });

  await test('auth invalid credentials rejected', async () => {
    const r = await jsonReq(port, 'POST', '/api/v1/auth/login', { email: 'student@iiuc.test', password: 'wrong' });
    assert.strictEqual(r.status, 401);
  });

  await test('authorization: non-admin cannot access admin stats', async () => {
    const cookie = await loginAs(port, 'student@iiuc.test', 'Password123!');
    const r = await jsonReq(port, 'GET', '/api/v1/admin/stats', null, cookie);
    assert.strictEqual(r.status, 403);
  });

  await test('admin can access stats and user list', async () => {
    const cookie = await loginAs(port, 'admin@iiuc.test', 'Password123!');
    const stats = await jsonReq(port, 'GET', '/api/v1/admin/stats', null, cookie);
    assert.strictEqual(stats.status, 200);
    assert.ok(stats.body.data.stats.users >= 3);
    const users = await jsonReq(port, 'GET', '/api/v1/admin/users', null, cookie);
    assert.strictEqual(users.status, 200);
    assert.ok(Array.isArray(users.body.data.items));
  });

  await test('campus/map data: admin creates campus location and authenticated list returns it', async () => {
    const cookie = await loginAs(port, 'admin@iiuc.test', 'Password123!');
    const cat = await get("SELECT id FROM categories WHERE kind='campus' LIMIT 1");
    const created = await jsonReq(port, 'POST', '/api/v1/campus', { name: 'CSE Building', latitude: 22.47, longitude: 91.79, categoryId: cat.id, isActive: true }, cookie);
    assert.strictEqual(created.status, 200);
    const list = await jsonReq(port, 'GET', '/api/v1/campus', null, cookie);
    assert.ok(list.body.data.items.some((i) => i.name === 'CSE Building'));
  });

  await test('markers: authenticated user can create; owner can update', async () => {
    const cookie = await loginAs(port, 'student@iiuc.test', 'Password123!');
    const created = await jsonReq(port, 'POST', '/api/v1/markers', { title: 'Study Spot', latitude: 22.471, longitude: 91.791 }, cookie);
    assert.strictEqual(created.status, 200);
    const id = created.body.data.item.id;
    const updated = await jsonReq(port, 'PATCH', `/api/v1/markers/${id}`, { title: 'Study Spot 2' }, cookie);
    assert.strictEqual(updated.status, 200);
  });

  await test('GPS/location: update requires sharing enabled and validates coords', async () => {
    const cookie = await loginAs(port, 'student@iiuc.test', 'Password123!');
    const bad = await jsonReq(port, 'POST', '/api/v1/location/update', { latitude: 999, longitude: 1 }, cookie);
    assert.ok([400, 403].includes(bad.status));
    const prefs = await jsonReq(port, 'POST', '/api/v1/location/prefs', { isSharing: true, audience: 'all_authenticated', durationMinutes: 30 }, cookie);
    assert.strictEqual(prefs.status, 200);
    const okUpd = await jsonReq(port, 'POST', '/api/v1/location/update', { latitude: 22.471, longitude: 91.791, accuracy: 12 }, cookie);
    assert.strictEqual(okUpd.status, 200);
    const stop = await jsonReq(port, 'POST', '/api/v1/location/stop', {}, cookie);
    assert.strictEqual(stop.status, 200);
  });

  await test('privacy: viewer audience filtering hides non-authorized live locations', async () => {
    const locSvc = require(path.join(root, 'src/modules/locations/service'));
    const sid = await seedUser({ email: 'sharer@iiuc.test', display_name: 'Sharer', role: 'student' });
    await run("UPDATE sharing_preferences SET is_sharing=1,audience='teachers',updated_at=? WHERE user_id=?", [new Date().toISOString(), sid]);
    const exp = new Date(Date.now() + 3600000).toISOString();
    await run('INSERT INTO live_locations(user_id,latitude,longitude,accuracy,recorded_at,expires_at) VALUES (?,?,?,?,?,?) ON CONFLICT(user_id) DO UPDATE SET latitude=excluded.latitude,longitude=excluded.longitude,recorded_at=excluded.recorded_at,expires_at=excluded.expires_at', [sid, 22.47, 91.79, 5, new Date().toISOString(), exp]);
    const studentView = await locSvc.listVisible({ id: 999, role: 'student' });
    assert.ok(!studentView.some((r) => r.userId === sid), 'student should not see teachers-only location');
    const teacherView = await locSvc.listVisible({ id: 998, role: 'teacher' });
    assert.ok(teacherView.some((r) => r.userId === sid), 'teacher should see teachers-only location');
  });

  await test('socket contract: handlers register expected events (mock)', async () => {
    const { registerSockets } = require(path.join(root, 'src/sockets/index'));
    const handlers = {};
    const socket = {
      request: { session: { user: { id: 1, role: 'student', display_name: 'S' } } },
      user: null,
      join() {},
      emit() {},
      on(event, fn) { handlers[event] = fn; },
      disconnect() {},
    };
    const io = { to() { return { emit() {} }; }, emit() {}, use(fn) { if (fn.length === 2) fn(socket, () => {}); }, on(event, fn) { if (event === 'connection') Promise.resolve(fn(socket)).catch(() => {}); } };
    registerSockets(io, (req, _res, next) => next());
    await new Promise((r) => setTimeout(r, 80));
    ['snapshot:request','location:status','location:update','location:stop','location:pause','location:resume','marker:join','marker:leave'].forEach((ev) => {
      assert.strictEqual(typeof handlers[ev], 'function', `missing socket event ${ev}`);
    });
  });

  await test('admin: disabling user removes live location (privacy/safety)', async () => {
    const cookie = await loginAs(port, 'admin@iiuc.test', 'Password123!');
    const uid = await seedUser({ email: 'disable@iiuc.test', display_name: 'DisableMe', role: 'student' });
    await run("UPDATE sharing_preferences SET is_sharing=1,audience='all_authenticated',expires_at=?,updated_at=? WHERE user_id=?", [new Date(Date.now()+3600000).toISOString(), new Date().toISOString(), uid]);
    await run('INSERT INTO live_locations(user_id,latitude,longitude,recorded_at,expires_at) VALUES (?,?,?,?,?)', [uid, 22.47, 91.79, new Date().toISOString(), new Date(Date.now()+3600000).toISOString()]);
    const r = await jsonReq(port, 'PATCH', `/api/v1/admin/users/${uid}`, { isActive: false }, cookie);
    assert.strictEqual(r.status, 200);
    const loc = await get('SELECT * FROM live_locations WHERE user_id=?', [uid]);
    assert.ok(!loc, 'live location should be removed after disable');
  });

  await test('registration: pending until an admin approves, then login succeeds', async () => {
    const reg = await jsonReq(port, 'POST', '/api/v1/auth/register', {
      email: 'pending@iiuc.test', password: 'Password123!', displayName: 'Pending User',
      role: 'student', termsAccepted: true,
    });
    assert.strictEqual(reg.status, 200, JSON.stringify(reg.body));
    assert.strictEqual(reg.body.data.pending, true);
    assert.strictEqual(reg.body.data.user.approval_status, 'pending');
    assert.strictEqual(reg.body.data.user.is_active, false);

    const denied = await jsonReq(port, 'POST', '/api/v1/auth/login', { email: 'pending@iiuc.test', password: 'Password123!' });
    assert.strictEqual(denied.status, 403);
    assert.strictEqual(denied.body.error.code, 'REGISTRATION_PENDING');

    const adminCookie = await loginAs(port, 'admin@iiuc.test', 'Password123!');
    const uid = reg.body.data.user.id;
    const approved = await jsonReq(port, 'POST', `/api/v1/admin/users/${uid}/approve`, {}, adminCookie);
    assert.strictEqual(approved.status, 200);
    assert.strictEqual(approved.body.data.item.approval_status, 'approved');
    assert.strictEqual(approved.body.data.item.is_active, 1);

    const loggedIn = await jsonReq(port, 'POST', '/api/v1/auth/login', { email: 'pending@iiuc.test', password: 'Password123!' });
    assert.strictEqual(loggedIn.status, 200);
  });

  await test('selected audience: only explicitly named viewers can see the point', async () => {
    const sharerId = await seedUser({ email: 'selector@iiuc.test', display_name: 'Selector', role: 'student' });
    const allowedId = await seedUser({ email: 'allowed@iiuc.test', display_name: 'Allowed', role: 'student' });
    const otherId = await seedUser({ email: 'other@iiuc.test', display_name: 'Other', role: 'student' });
    const cookie = await loginAs(port, 'selector@iiuc.test', 'Password123!');

    const prefs = await jsonReq(port, 'POST', '/api/v1/location/prefs', {
      isSharing: true, audience: 'selected', durationMinutes: 30, selectedUserIds: [allowedId],
    }, cookie);
    assert.strictEqual(prefs.status, 200, JSON.stringify(prefs.body));
    assert.deepStrictEqual(prefs.body.data.prefs.selectedUserIds, [allowedId]);

    const upd = await jsonReq(port, 'POST', '/api/v1/location/update', { latitude: 22.47, longitude: 91.79, accuracy: 8 }, cookie);
    assert.strictEqual(upd.status, 200);

    const locSvc = require(path.join(root, 'src/modules/locations/service'));
    const allowedView = await locSvc.listVisible({ id: allowedId, role: 'student' });
    assert.ok(allowedView.some((r) => Number(r.userId) === Number(sharerId)), 'selected viewer should see the point');
    const otherView = await locSvc.listVisible({ id: otherId, role: 'student' });
    assert.ok(!otherView.some((r) => Number(r.userId) === Number(sharerId)), 'unselected viewer must not see the point');

    // Selected data must go to personal rooms, never a shared aud:selected room.
    const { emitLocationUpdate } = require(path.join(root, 'src/modules/locations/delivery'));
    const rooms = [];
    const fakeIo = { to(room) { rooms.push(room); return { emit() {} }; }, emit() {} };
    const prefsRow = await get('SELECT * FROM sharing_preferences WHERE user_id=?', [sharerId]);
    const locRow = await get('SELECT * FROM live_locations WHERE user_id=?', [sharerId]);
    await emitLocationUpdate(fakeIo, { id: sharerId, display_name: 'Selector', role: 'student' }, locRow, prefsRow);
    assert.deepStrictEqual(rooms, [`user:${allowedId}`]);
  });

  await test('pause/resume: point is removed on pause and restored on resume', async () => {
    const uid = await seedUser({ email: 'pauser@iiuc.test', display_name: 'Pauser', role: 'student' });
    const cookie = await loginAs(port, 'pauser@iiuc.test', 'Password123!');
    const prefs = await jsonReq(port, 'POST', '/api/v1/location/prefs', { isSharing: true, audience: 'all_authenticated', durationMinutes: 30 }, cookie);
    assert.strictEqual(prefs.status, 200);
    const upd = await jsonReq(port, 'POST', '/api/v1/location/update', { latitude: 22.47, longitude: 91.79, accuracy: 9 }, cookie);
    assert.strictEqual(upd.status, 200);
    assert.ok(await get('SELECT * FROM live_locations WHERE user_id=?', [uid]));

    const paused = await jsonReq(port, 'POST', '/api/v1/location/pause', {}, cookie);
    assert.strictEqual(paused.status, 200);
    assert.strictEqual(paused.body.data.prefs.is_sharing, 0);
    assert.strictEqual(paused.body.data.prefs.paused, true);
    assert.ok(!(await get('SELECT * FROM live_locations WHERE user_id=?', [uid])), 'pause should remove the live point');

    const resumed = await jsonReq(port, 'POST', '/api/v1/location/resume', {}, cookie);
    assert.strictEqual(resumed.status, 200);
    assert.strictEqual(resumed.body.data.prefs.is_sharing, 1);
    assert.strictEqual(resumed.body.data.prefs.audience, 'all_authenticated');
  });

  await test('stale sweep: points older than 60s are removed and reported', async () => {
    const uid = await seedUser({ email: 'stale@iiuc.test', display_name: 'Stale', role: 'student' });
    await run("UPDATE sharing_preferences SET is_sharing=1,audience='all_authenticated',updated_at=? WHERE user_id=?", [new Date().toISOString(), uid]);
    await run('INSERT INTO live_locations(user_id,latitude,longitude,recorded_at,expires_at) VALUES (?,?,?,?,?)', [
      uid, 22.47, 91.79, new Date(Date.now() - 120000).toISOString(), new Date(Date.now() + 3600000).toISOString(),
    ]);
    const locSvc = require(path.join(root, 'src/modules/locations/service'));
    const reported = await locSvc.sweepStale();
    assert.ok(reported.map(Number).includes(Number(uid)), 'sweep should report the stale user');
    assert.ok(!(await get('SELECT * FROM live_locations WHERE user_id=?', [uid])), 'stale point should be deleted');
  });

  await test('change-password: wrong current rejected; correct change keeps current session, drops others, and rotates credentials', async () => {
    await seedUser({ email: 'changepw@iiuc.test', password: 'Password123!', display_name: 'ChangePw', role: 'student' });
    const cookie = await loginAs(port, 'changepw@iiuc.test', 'Password123!');
    const otherCookie = await loginAs(port, 'changepw@iiuc.test', 'Password123!');

    const wrong = await jsonReq(port, 'POST', '/api/v1/auth/change-password', { currentPassword: 'WrongPass123!', newPassword: 'NewPassword123!' }, cookie);
    assert.strictEqual(wrong.status, 403, JSON.stringify(wrong.body));
    assert.strictEqual(wrong.body.error.code, 'INVALID_CURRENT_PASSWORD');
    assert.strictEqual(wrong.body.error.message, 'Current password is incorrect');

    const changed = await jsonReq(port, 'POST', '/api/v1/auth/change-password', { currentPassword: 'Password123!', newPassword: 'NewPassword123!' }, cookie);
    assert.strictEqual(changed.status, 200, JSON.stringify(changed.body));
    assert.strictEqual(changed.body.data.changed, true);

    const me = await jsonReq(port, 'GET', '/api/v1/auth/me', null, cookie);
    assert.strictEqual(me.status, 200, 'current session should survive password change');
    const otherMe = await jsonReq(port, 'GET', '/api/v1/auth/me', null, otherCookie);
    assert.strictEqual(otherMe.status, 401, 'other session should be destroyed on password change');

    const out = await jsonReq(port, 'POST', '/api/v1/auth/logout', {}, cookie);
    assert.strictEqual(out.status, 200, JSON.stringify(out.body));

    const oldLogin = await jsonReq(port, 'POST', '/api/v1/auth/login', { email: 'changepw@iiuc.test', password: 'Password123!' });
    assert.strictEqual(oldLogin.status, 401, 'old password should no longer work');

    const newLogin = await jsonReq(port, 'POST', '/api/v1/auth/login', { email: 'changepw@iiuc.test', password: 'NewPassword123!' });
    assert.strictEqual(newLogin.status, 200, JSON.stringify(newLogin.body));
  });

  await test('admin delete-user: hard delete removes account (login fails, user gone), own account protected', async () => {
    const uid = await seedUser({ email: 'delete-me@iiuc.test', password: 'Password123!', display_name: 'DeleteMe', role: 'student' });
    const victimCookie = await loginAs(port, 'delete-me@iiuc.test', 'Password123!');
    const adminCookie = await loginAs(port, 'admin@iiuc.test', 'Password123!');

    const adminMe = await jsonReq(port, 'GET', '/api/v1/auth/me', null, adminCookie);
    assert.strictEqual(adminMe.status, 200, JSON.stringify(adminMe.body));
    const own = await jsonReq(port, 'DELETE', `/api/v1/admin/users/${adminMe.body.data.user.id}`, null, adminCookie);
    assert.strictEqual(own.status, 403, 'admin cannot delete own account');

    const del = await jsonReq(port, 'DELETE', `/api/v1/admin/users/${uid}`, null, adminCookie);
    assert.strictEqual(del.status, 200, JSON.stringify(del.body));
    assert.strictEqual(del.body.data.deleted, true);

    const gone = await jsonReq(port, 'GET', `/api/v1/admin/users/${uid}`, null, adminCookie);
    assert.strictEqual(gone.status, 404, 'deleted user should be gone');

    const relogin = await jsonReq(port, 'POST', '/api/v1/auth/login', { email: 'delete-me@iiuc.test', password: 'Password123!' });
    assert.strictEqual(relogin.status, 401, 'deleted user cannot log in');

    const stale = await jsonReq(port, 'GET', '/api/v1/auth/me', null, victimCookie);
    assert.strictEqual(stale.status, 401, 'deleted user session should be invalid');
  });

  await test('notices board: admin creates notice visible to student, empty title rejected, delete removes it', async () => {
    const adminCookie = await loginAs(port, 'admin@iiuc.test', 'Password123!');

    const bad = await jsonReq(port, 'POST', '/api/v1/admin/notices', { title: '', body: 'Hello' }, adminCookie);
    assert.strictEqual(bad.status, 400, JSON.stringify(bad.body));

    const created = await jsonReq(port, 'POST', '/api/v1/admin/notices', { title: 'Test Notice', body: 'Hello board' }, adminCookie);
    assert.strictEqual(created.status, 200, JSON.stringify(created.body));
    const id = created.body.data.item.id;
    assert.ok(id, 'notice id missing');

    await seedUser({ email: 'notices-student@iiuc.test', display_name: 'NoticeStudent', role: 'student' });
    const studentCookie = await loginAs(port, 'notices-student@iiuc.test', 'Password123!');
    const list = await jsonReq(port, 'GET', '/api/v1/notices', null, studentCookie);
    assert.strictEqual(list.status, 200, JSON.stringify(list.body));
    assert.ok(list.body.data.items.some((i) => i.id === id && i.title === 'Test Notice'), 'student should see the notice');

    const del = await jsonReq(port, 'DELETE', `/api/v1/admin/notices/${id}`, null, adminCookie);
    assert.strictEqual(del.status, 200, JSON.stringify(del.body));

    const after = await jsonReq(port, 'GET', '/api/v1/notices', null, studentCookie);
    assert.strictEqual(after.status, 200);
    assert.ok(!after.body.data.items.some((i) => i.id === id), 'deleted notice should no longer be listed');
  });

  await new Promise((resolve) => server.close(resolve));
  try { db.close(); } catch {}
  const failed = results.filter((r) => !r.ok);
  console.log(`\n${results.length - failed.length}/${results.length} passed`);
  try { fs.rmSync(tmp, { recursive: true, force: true }); } catch {}
  process.exit(failed.length ? 1 : 0);
})().catch((e) => { console.error(e); process.exit(1); });

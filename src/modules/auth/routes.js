'use strict';
const express = require('express');
const { asyncHandler, ok, fail } = require('../../utils/http');
const { requireAuth } = require('../../middleware/auth');
const config = require('../../config/env');
const auth = require('./service');

const router = express.Router();

router.post('/register', asyncHandler(async (req, res) => {
  const body = req.body || {};
  if (body.password !== undefined && body.confirmPassword !== undefined && body.password !== body.confirmPassword) {
    return fail(res, 400, 'VALIDATION', 'Passwords do not match');
  }
  try {
    const user = await auth.register(body);
    // Self-registration never creates a session: an administrator must approve
    // the request before the account can sign in.
    ok(res, { user, pending: true });
  } catch (e) {
    fail(res, e.status || 500, e.code || 'ERROR', e.message, e.details);
  }
}));

router.post('/login', asyncHandler(async (req, res) => {
  try {
    const user = await auth.login(req.body || {});
    req.session.user = user;
    ok(res, { user });
  } catch (e) {
    fail(res, e.status || 500, e.code || 'ERROR', e.message, e.details);
  }
}));

router.post('/logout', requireAuth, (req, res) => {
  req.session.destroy(() => {
    res.clearCookie(config.sessionCookie.name || 'connect.sid');
    ok(res, { loggedOut: true });
  });
});

router.post('/change-password', requireAuth, asyncHandler(async (req, res) => {
  try {
    await auth.changePassword(req.user.id, req.body || {});
  } catch (e) {
    return fail(res, e.status || 500, e.code || 'ERROR', e.message, e.details);
  }
  // Best effort: destroy this user's other sessions, keep the current one.
  // connect-sqlite3's store.all() returns a sid-less array, so first try a
  // direct DELETE on the sessions DB (config.sessionDbPath, as used by
  // createSessionStore() in src/server.js); fall back to store.all() on any
  // failure. The password change already succeeded, so never fail here.
  let cleanedViaDb = false;
  if (config.sessionDbPath && req.sessionID) {
    try {
      const sqlite3 = require('sqlite3');
      await new Promise((resolve, reject) => {
        const db = new sqlite3.Database(config.sessionDbPath, sqlite3.OPEN_READWRITE, (openErr) => {
          // Note: db.close(cb) never invokes cb when open failed, so close
          // fire-and-forget and settle the promise immediately.
          if (openErr) {
            try { db.close(); } catch { /* ignore */ }
            reject(openErr);
            return;
          }
          db.run(
            "DELETE FROM sessions WHERE sid <> ? AND CAST(json_extract(sess, '$.user.id') AS INTEGER) = ?",
            [req.sessionID, Number(req.user.id)],
            (runErr) => {
              try { db.close(); } catch { /* ignore */ }
              if (runErr) {
                reject(runErr);
                return;
              }
              cleanedViaDb = true;
              resolve();
            }
          );
        });
      });
    } catch {
      cleanedViaDb = false;
    }
  }
  if (!cleanedViaDb) {
    try {
      const store = req.sessionStore;
      if (store && typeof store.all === 'function' && typeof store.destroy === 'function') {
        const sessions = await new Promise((resolve, reject) => {
          store.all((err, all) => (err ? reject(err) : resolve(all)));
        });
        if (sessions && !Array.isArray(sessions)) {
          for (const [sid, sess] of Object.entries(sessions)) {
            if (sid === req.sessionID) continue;
            if (sess && sess.user && Number(sess.user.id) === Number(req.user.id)) {
              await new Promise((resolve) => store.destroy(sid, () => resolve()));
            }
          }
        }
      }
    } catch {
      // Session cleanup is best effort; the password change already succeeded.
    }
  }
  ok(res, { changed: true });
}));

router.get('/me', requireAuth, asyncHandler(async (req, res) => {
  const fresh = await auth.getSessionUser(req.user.id);
  if (!fresh || !fresh.is_active || (fresh.approval_status || 'approved') !== 'approved') {
    return req.session.destroy(() => {
      res.clearCookie(config.sessionCookie.name || 'connect.sid');
      fail(res, 401, 'UNAUTHORIZED', 'Session is no longer active');
    });
  }
  ok(res, { user: auth.safeUser(fresh) });
}));

module.exports = router;

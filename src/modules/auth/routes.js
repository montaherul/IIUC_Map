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

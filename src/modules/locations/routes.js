'use strict';
const express = require('express');
const { asyncHandler, ok, fail } = require('../../utils/http');
const { requireAuth } = require('../../middleware/auth');
const svc = require('./service');
const { emitLocationUpdate, emitLocationRemoved } = require('./delivery');

const router = express.Router();

// GPS updates are throttled per authenticated user. The browser may report
// several positions per second; the server only stores/broadcasts one per
// second so a single client cannot flood peers or SQLite.
const lastUpdateAt = new Map();
const UPDATE_THROTTLE_MS = 1000;

router.use(requireAuth);

router.get('/status', asyncHandler(async (req, res) => ok(res, await svc.getStatus(req.user.id))));

router.get('/prefs', asyncHandler(async (req, res) => ok(res, { prefs: await svc.getPrefs(req.user.id) })));

router.get('/audience-candidates', asyncHandler(async (req, res) => {
  ok(res, { items: await svc.listAudienceCandidates(req.user.id) });
}));

router.post('/prefs', asyncHandler(async (req, res) => {
  try {
    const prefs = await svc.setPrefs(req.user.id, req.body || {});
    if (!prefs.is_sharing) emitLocationRemoved(req.app.get('io'), req.user.id, 'stopped');
    ok(res, { prefs });
  } catch (e) {
    fail(res, e.status || 400, e.code || 'ERROR', e.message, e.details);
  }
}));

router.post('/update', asyncHandler(async (req, res) => {
  const now = Date.now();
  const previous = lastUpdateAt.get(req.user.id) || 0;
  if (now - previous < UPDATE_THROTTLE_MS) {
    return ok(res, { throttled: true, retryAfterMs: UPDATE_THROTTLE_MS - (now - previous) });
  }
  try {
    const loc = await svc.upsertLive(req.user.id, req.body || {});
    lastUpdateAt.set(req.user.id, now);
    const prefs = await svc.getPrefs(req.user.id);
    await emitLocationUpdate(req.app.get('io'), req.user, loc, prefs);
    ok(res, { location: loc, prefs });
  } catch (e) {
    if (e.code === 'EXPIRED' || e.code === 'NOT_SHARING' || e.code === 'PAUSED') {
      emitLocationRemoved(req.app.get('io'), req.user.id, String(e.code).toLowerCase());
    }
    fail(res, e.status || 400, e.code || 'ERROR', e.message, e.details);
  }
}));

router.post('/pause', asyncHandler(async (req, res) => {
  const prefs = await svc.pause(req.user.id);
  emitLocationRemoved(req.app.get('io'), req.user.id, 'paused');
  ok(res, { paused: true, prefs });
}));

router.post('/resume', asyncHandler(async (req, res) => {
  try {
    const prefs = await svc.resume(req.user.id, req.body || {});
    ok(res, { resumed: true, prefs });
  } catch (e) {
    fail(res, e.status || 400, e.code || 'ERROR', e.message, e.details);
  }
}));

router.post('/stop', asyncHandler(async (req, res) => {
  lastUpdateAt.delete(req.user.id);
  const prefs = await svc.stop(req.user.id);
  emitLocationRemoved(req.app.get('io'), req.user.id, 'stopped');
  ok(res, { stopped: true, prefs });
}));

router.get('/visible', asyncHandler(async (req, res) => ok(res, { items: await svc.listVisible(req.user) })));

module.exports = router;

'use strict';
const express = require('express');
const { asyncHandler, ok, fail } = require('../../utils/http');
const { requireAuth, requireRole } = require('../../middleware/auth');
const svc = require('./service');

const router = express.Router();
router.get('/', requireAuth, asyncHandler(async (_req, res) => {
  ok(res, { items: await svc.listNotices({}) });
}));

const adminRouter = express.Router();
adminRouter.use(requireAuth, requireRole('admin'));

function send(res, r, okStatus = 200) {
  if (!r) return fail(res, 500, 'INTERNAL', 'No result');
  if (r.notFound) return fail(res, 404, 'NOT_FOUND', r.message || 'Notice not found');
  if (r.forbidden) return fail(res, 403, 'FORBIDDEN', r.message || 'Forbidden');
  if (r.validation) return fail(res, 400, 'VALIDATION', r.message || 'Invalid input');
  if (r.conflict) return fail(res, 409, 'CONFLICT', r.message || 'Conflict');
  return ok(res, r.deleted ? { deleted: true } : { item: r.item }, undefined);
}

adminRouter.get('/', asyncHandler(async (_req, res) => {
  ok(res, { items: await svc.listNotices({ admin: true }) });
}));
adminRouter.post('/', asyncHandler(async (req, res) => send(res, await svc.createNotice(req.body || {}, req.user.id), 201)));
adminRouter.patch('/:id', asyncHandler(async (req, res) => send(res, await svc.updateNotice(req.params.id, req.body || {}, req.user.id))));
adminRouter.delete('/:id', asyncHandler(async (req, res) => send(res, await svc.deleteNotice(req.params.id, req.user.id))));

module.exports = { router, adminRouter };

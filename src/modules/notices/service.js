'use strict';
const { all, get, run } = require('../../db/sqlite');
const { nowIso } = require('../../utils/http');
const audit = require('../audit/service');
const {
  asString, validateId, validateBool, LIMITS, ValidationError,
} = require('../../utils/validation');

const TITLE_MAX = LIMITS.title || 120;
const BODY_MAX = LIMITS.description || 2000;

function toItem(row) {
  if (!row) return null;
  return {
    id: row.id,
    title: row.title,
    body: row.body,
    is_active: row.is_active,
    created_at: row.created_at,
    updated_at: row.updated_at,
  };
}

async function listNotices({ admin = false } = {}) {
  const rows = await all(
    `SELECT id, title, body, is_active, created_at, updated_at FROM notices
     ${admin ? '' : 'WHERE is_active=1'}
     ORDER BY created_at DESC, id DESC`
  );
  return rows.map(toItem);
}

async function getNotice(id) {
  const row = await get(
    'SELECT id, title, body, is_active, created_at, updated_at FROM notices WHERE id=?',
    [validateId(id)]
  );
  return toItem(row);
}

async function createNotice(data = {}, actorId) {
  try {
    const title = asString(data.title, 'title', { required: true, max: TITLE_MAX });
    const body = asString(data.body, 'body', { required: true, max: BODY_MAX });
    const now = nowIso();
    const result = await run(
      'INSERT INTO notices(title, body, is_active, created_by, created_at, updated_at) VALUES (?, ?, 1, ?, ?, ?)',
      [title, body, actorId == null ? null : Number(actorId), now, now]
    );
    await audit.log(actorId, 'notice.create', 'notice', result.lastID, { title });
    return { item: await getNotice(result.lastID) };
  } catch (e) {
    if (e instanceof ValidationError) return { validation: true, message: e.message };
    throw e;
  }
}

async function updateNotice(id, data = {}, actorId) {
  try {
    const nid = validateId(id);
    const current = await getNotice(nid);
    if (!current) return { notFound: true };
    const title = data.title !== undefined
      ? asString(data.title, 'title', { required: true, max: TITLE_MAX })
      : current.title;
    const body = data.body !== undefined
      ? asString(data.body, 'body', { required: true, max: BODY_MAX })
      : current.body;
    const activeInput = data.isActive !== undefined ? data.isActive : data.is_active;
    const isActive = activeInput != null
      ? (validateBool(activeInput, 'isActive', !!current.is_active) ? 1 : 0)
      : current.is_active;
    await run(
      'UPDATE notices SET title=?, body=?, is_active=?, updated_at=? WHERE id=?',
      [title, body, isActive, nowIso(), nid]
    );
    await audit.log(actorId, 'notice.update', 'notice', nid, { title });
    return { item: await getNotice(nid) };
  } catch (e) {
    if (e instanceof ValidationError) return { validation: true, message: e.message };
    throw e;
  }
}

async function deleteNotice(id, actorId) {
  try {
    const nid = validateId(id);
    const current = await getNotice(nid);
    if (!current) return { notFound: true };
    await run('DELETE FROM notices WHERE id=?', [nid]);
    await audit.log(actorId, 'notice.delete', 'notice', nid, { title: current.title });
    return { deleted: true };
  } catch (e) {
    if (e instanceof ValidationError) return { validation: true, message: e.message };
    throw e;
  }
}

module.exports = { listNotices, getNotice, createNotice, updateNotice, deleteNotice };

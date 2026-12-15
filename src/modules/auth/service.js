'use strict';
const bcrypt = require('bcrypt');
const { get, run } = require('../../db/sqlite');
const { nowIso } = require('../../utils/http');
const config = require('../../config/env');
const { normalizeEmail, validatePassword, asString, LIMITS, ValidationError } = require('../../utils/validation');

const SELF_REGISTER_ROLES = new Set(['student', 'teacher']);

function safeUser(row) {
  if (!row) return null;
  return {
    id: row.id,
    email: row.email,
    display_name: row.display_name,
    role: row.role,
    is_active: !!row.is_active,
    approval_status: row.approval_status || 'approved',
  };
}

async function findUserByEmail(email) {
  const n = normalizeEmail(email, { required: false });
  if (!n) return null;
  return get(
    `SELECT u.*, r.name AS role FROM users u JOIN roles r ON r.id = u.role_id WHERE lower(u.email) = ?`,
    [n]
  );
}

async function getSessionUser(userId) {
  return get(
    `SELECT u.id, u.email, u.display_name, u.is_active, u.approval_status, r.name AS role
     FROM users u JOIN roles r ON r.id = u.role_id WHERE u.id = ?`,
    [userId]
  );
}

async function register({ email, password, displayName, role: requestedRole, termsAccepted, studentId } = {}) {
  if (!config.registrationEnabled) throw Object.assign(new Error('Registration disabled'), { status: 403, code: 'REG_DISABLED' });
  const normalizedEmail = normalizeEmail(email);
  const name = asString(displayName, 'displayName', { required: true, max: LIMITS.displayName });
  const roleName = SELF_REGISTER_ROLES.has(String(requestedRole || 'student').toLowerCase())
    ? String(requestedRole || 'student').toLowerCase()
    : null;
  if (!roleName) throw new ValidationError('Role request must be student or teacher');
  if (!termsAccepted) throw new ValidationError('Terms consent is required');
  validatePassword(password);
  const existing = await findUserByEmail(normalizedEmail);
  if (existing) throw Object.assign(new Error('Registration could not be completed'), { status: 409, code: 'CONFLICT' });
  const role = await get('SELECT id FROM roles WHERE name = ?', [roleName]);
  if (!role) throw new ValidationError('Role unavailable');
  const hash = await bcrypt.hash(password, 12);
  const now = nowIso();
  void studentId;
  const r = await run(
    `INSERT INTO users(email, password_hash, display_name, role_id, is_active, approval_status, created_at, updated_at)
     VALUES (?, ?, ?, ?, 0, 'pending', ?, ?)`,
    [normalizedEmail, hash, name, role.id, now, now]
  );
  await run('INSERT INTO sharing_preferences(user_id, is_sharing, audience, updated_at) VALUES (?, 0, \'none\', ?)', [r.lastID, now]);
  return safeUser(await getSessionUser(r.lastID));
}

async function login({ email, password } = {}) {
  const normalizedEmail = normalizeEmail(email);
  const pwd = typeof password === 'string' ? password : '';
  const user = await findUserByEmail(normalizedEmail);
  if (!user) throw Object.assign(new Error('Invalid credentials'), { status: 401, code: 'INVALID_CREDENTIALS' });
  const match = await bcrypt.compare(pwd, user.password_hash);
  if (!match) throw Object.assign(new Error('Invalid credentials'), { status: 401, code: 'INVALID_CREDENTIALS' });

  const approval = user.approval_status || 'approved';
  if (approval === 'pending') {
    throw Object.assign(new Error('Your account is awaiting administrator approval'), { status: 403, code: 'REGISTRATION_PENDING' });
  }
  if (approval === 'rejected') {
    throw Object.assign(new Error('Your registration request was declined'), { status: 403, code: 'REGISTRATION_REJECTED' });
  }
  if (!user.is_active) {
    throw Object.assign(new Error('This account is disabled'), { status: 403, code: 'ACCOUNT_DISABLED' });
  }
  return safeUser(user);
}

async function changePassword(userId, { currentPassword, newPassword } = {}) {
  if (typeof currentPassword !== 'string' || !currentPassword) {
    throw new ValidationError('currentPassword is required');
  }
  validatePassword(newPassword);
  const user = await get(
    `SELECT u.*, r.name AS role FROM users u JOIN roles r ON r.id = u.role_id WHERE u.id = ?`,
    [userId]
  );
  if (!user) throw Object.assign(new Error('Authentication required'), { status: 401, code: 'UNAUTHORIZED' });
  const match = await bcrypt.compare(currentPassword, user.password_hash);
  if (!match) throw Object.assign(new Error('Current password is incorrect'), { status: 403, code: 'INVALID_CURRENT_PASSWORD' });
  const hash = await bcrypt.hash(newPassword, 12);
  await run('UPDATE users SET password_hash = ?, updated_at = ? WHERE id = ?', [hash, nowIso(), userId]);
}

module.exports = { register, login, changePassword, getSessionUser, findUserByEmail, safeUser };

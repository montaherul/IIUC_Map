const path = require('path');
require('dotenv').config();
const { buildTileConfig } = require('./mapTiles');

const root = path.resolve(__dirname, '..', '..');

function env(name, fallback) {
  const v = process.env[name];
  if (v === undefined || v === '') return fallback;
  return v;
}

function list(value, fallback = []) {
  const values = String(value || '')
    .split(',')
    .map((item) => item.trim())
    .filter(Boolean);
  return values.length ? values : fallback;
}

const corsOrigins = list(env('CORS_ORIGINS', env('CORS_ORIGIN', 'http://localhost:3000')), ['http://localhost:3000']);
const sameSiteRaw = String(env('COOKIE_SAMESITE', 'lax')).toLowerCase();
const cookieSameSite = ['lax', 'strict', 'none'].includes(sameSiteRaw) ? sameSiteRaw : 'lax';
const cookieSecureRaw = String(env('COOKIE_SECURE', '')).toLowerCase();
const cookieSecure = cookieSecureRaw
  ? ['1', 'true', 'yes'].includes(cookieSecureRaw)
  : (cookieSameSite === 'none' || env('NODE_ENV', 'development') === 'production');

const config = {
  nodeEnv: env('NODE_ENV', 'development'),
  port: Number(env('PORT', '3000')),
  host: env('HOST', '127.0.0.1'),
  baseUrl: env('BASE_URL', 'http://localhost:3000'),
  appName: env('APP_NAME', 'IIUC Live Campus Map'),
  sessionSecret: env('SESSION_SECRET', 'dev-insecure-secret-change-me'),
  databasePath: path.resolve(root, env('DATABASE_PATH', './data/app.db')),
  sessionDbPath: path.resolve(root, env('SESSION_DB_PATH', './data/sessions.db')),
  trustProxy: env('TRUST_PROXY', '0') === '1',
  corsOrigin: corsOrigins[0],
  corsOrigins,
  registrationEnabled: env('REGISTRATION_ENABLED', '1') === '1',
  adminBootstrapEmail: env('ADMIN_BOOTSTRAP_EMAIL', ''),
  adminBootstrapPassword: env('ADMIN_BOOTSTRAP_PASSWORD', ''),
  sessionCookie: {
    name: env('SESSION_COOKIE_NAME', 'connect.sid'),
    sameSite: cookieSameSite,
    secure: cookieSecure,
    domain: env('COOKIE_DOMAIN', '') || undefined,
  },
  staleSweepMs: Number(env('STALE_SWEEP_MS', '30000')) || 30000,
  tiles: buildTileConfig(process.env),
  root,
};

module.exports = config;

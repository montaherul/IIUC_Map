'use strict';
/*
 * Read-only resource snapshot for deployment evidence and capacity checks.
 * Usage: npm run check:resources
 */
const fs = require('fs');
const path = require('path');
const config = require('../src/config/env');
const { get } = require('../src/db/sqlite');

function fileInfo(file) {
  try {
    const stat = fs.statSync(file);
    return { path: file, bytes: stat.size, modifiedAt: stat.mtime.toISOString() };
  } catch (_) {
    return { path: file, bytes: 0, missing: true };
  }
}

(async () => {
  const out = {
    checkedAt: new Date().toISOString(),
    node: process.version,
    platform: process.platform,
    arch: process.arch,
    pid: process.pid,
    uptimeSeconds: Math.floor(process.uptime()),
    memory: {
      rssMb: Math.round(process.memoryUsage().rss / 1024 / 1024),
      heapUsedMb: Math.round(process.memoryUsage().heapUsed / 1024 / 1024),
    },
    paths: {
      database: config.databasePath,
      sessions: config.sessionDbPath,
    },
    files: {
      database: fileInfo(config.databasePath),
      databaseWal: fileInfo(`${config.databasePath}-wal`),
      sessions: fileInfo(config.sessionDbPath),
    },
    config: {
      nodeEnv: config.nodeEnv,
      registrationEnabled: config.registrationEnabled,
      corsOrigins: config.corsOrigins,
      cookieSameSite: config.sessionCookie.sameSite,
      cookieSecure: config.sessionCookie.secure,
      staleSweepMs: config.staleSweepMs,
      tileProvider: config.tiles.defaultProviderId,
      tileProviderCount: config.tiles.providers.length,
    },
  };

  try {
    out.counts = {
      users: (await get('SELECT COUNT(*) AS n FROM users')).n,
      pendingUsers: (await get("SELECT COUNT(*) AS n FROM users WHERE approval_status='pending'")).n,
      activeUsers: (await get('SELECT COUNT(*) AS n FROM users WHERE is_active=1')).n,
      liveLocations: (await get('SELECT COUNT(*) AS n FROM live_locations')).n,
      sharingPreferences: (await get('SELECT COUNT(*) AS n FROM sharing_preferences WHERE is_sharing=1')).n,
      campusLocations: (await get('SELECT COUNT(*) AS n FROM campus_locations WHERE is_active=1')).n,
      markers: (await get('SELECT COUNT(*) AS n FROM markers WHERE is_active=1')).n,
      auditLogs: (await get('SELECT COUNT(*) AS n FROM audit_logs')).n,
    };
    out.database = 'ok';
  } catch (err) {
    out.database = 'error';
    out.databaseError = err.message;
  }

  console.log(JSON.stringify(out, null, 2));
  process.exit(out.database === 'ok' ? 0 : 1);
})().catch((err) => {
  console.error(err);
  process.exit(1);
});

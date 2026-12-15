'use strict';
/*
 * Team 3 (Live Campus Map) — client (frontend) dev/static server.
 *
 * Serves ONLY the static frontend in public/ on CLIENT_PORT (default 3003,
 * the assigned Team 3 client port). The API/backend runs separately on
 * SERVER port 4003 (see README: `npm run client` + Rust/Node server).
 * No dependencies — plain Node http/fs, works on Node >= 18.
 *
 * The frontend is preconfigured to call http://localhost:4003 when opened
 * from localhost (see public/js/config.js), so no manual API-URL editing
 * is needed after cloning.
 */
const http = require('http');
const fs = require('fs');
const path = require('path');

const ROOT = path.join(__dirname, '..');
const PUBLIC_DIR = path.join(ROOT, 'public');
const HOST = process.env.CLIENT_HOST || '127.0.0.1';
const PORT = Number(process.env.CLIENT_PORT || 3003);

const MIME = {
  '.html': 'text/html; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.js': 'application/javascript; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.map': 'application/json; charset=utf-8',
  '.png': 'image/png',
  '.jpg': 'image/jpeg',
  '.svg': 'image/svg+xml',
  '.ico': 'image/x-icon',
  '.woff': 'font/woff',
  '.woff2': 'font/woff2',
  '.txt': 'text/plain; charset=utf-8',
};

// Clean routes -> files (mirrors src/server.js page routes; /admin/* pages
// are static shells here — their JS checks the session via the API on 4003
// and redirects non-admins, same as on GitHub Pages).
const ROUTES = {
  '/': 'pages/index.html',
  '/index.html': 'pages/index.html',
  '/login': 'pages/login.html',
  '/register': 'pages/register.html',
  '/map': 'pages/map.html',
  '/map3d': 'pages/map3d.html',
  '/explore': 'pages/map3d.html',
  '/dashboard': 'pages/dashboard.html',
  '/live-location': 'pages/live-location.html',
  '/profile': 'pages/profile.html',
  '/settings': 'pages/settings.html',
};
const ADMIN_PAGES = ['dashboard', 'users', 'campus', 'markers', 'categories', 'locations', 'logs', 'settings', 'system-health'];

function resolveFile(urlPath) {
  const clean = decodeURIComponent(urlPath.split('?')[0]);
  if (ROUTES[clean]) return path.join(PUBLIC_DIR, ROUTES[clean]);
  const adminMatch = clean.match(/^\/admin\/([a-z-]+)$/);
  if (adminMatch && ADMIN_PAGES.includes(adminMatch[1])) {
    return path.join(PUBLIC_DIR, 'pages', 'admin', adminMatch[1] + '.html');
  }
  // Direct static files under public/ (css/, js/, vendor/, pages/, api/, ...)
  const candidate = path.join(PUBLIC_DIR, clean);
  if (candidate.startsWith(PUBLIC_DIR)) {
    if (fs.existsSync(candidate) && fs.statSync(candidate).isFile()) return candidate;
    const withHtml = candidate + '.html';
    if (fs.existsSync(withHtml)) return withHtml;
    const dirIndex = path.join(candidate, 'index.html');
    if (fs.existsSync(dirIndex)) return dirIndex;
  }
  return null;
}

const server = http.createServer((req, res) => {
  if (req.method !== 'GET' && req.method !== 'HEAD') {
    res.writeHead(405, { 'Content-Type': 'text/plain' });
    return res.end('Method Not Allowed');
  }
  const file = resolveFile(req.url || '/');
  if (!file) {
    res.writeHead(404, { 'Content-Type': 'text/plain; charset=utf-8' });
    return res.end('Not found');
  }
  const type = MIME[path.extname(file).toLowerCase()] || 'application/octet-stream';
  res.writeHead(200, { 'Content-Type': type, 'Cache-Control': 'no-store' });
  if (req.method === 'HEAD') return res.end();
  fs.createReadStream(file).pipe(res);
});

server.listen(PORT, HOST, () => {
  console.log(`IIUC client (static frontend) on http://${HOST}:${PORT}  (API server expected on http://localhost:4003)`);
});

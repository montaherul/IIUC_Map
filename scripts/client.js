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
 *
 * Sharing with others (LAN IP or a port-forward/tunnel to this port):
 * /api/* and /socket.io/* are proxied to the backend on SERVER_PORT, so
 * visitors on any hostname use the API same-origin through this port —
 * forward ONLY 3003 and everything (login, maps, live location) works.
 * Binding defaults to 0.0.0.0 so LAN addresses can reach it; set
 * CLIENT_HOST=127.0.0.1 to restrict to this machine.
 */
const http = require('http');
const fs = require('fs');
const path = require('path');

const ROOT = path.join(__dirname, '..');
const PUBLIC_DIR = path.join(ROOT, 'public');
const HOST = process.env.CLIENT_HOST || '0.0.0.0';
const PORT = Number(process.env.CLIENT_PORT || 3003);
const API_HOST = '127.0.0.1';
const API_PORT = Number(process.env.SERVER_PORT || 4003);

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
const ADMIN_PAGES = ['dashboard', 'users', 'campus', 'markers', 'categories', 'locations', 'logs', 'settings', 'system-health', 'notices'];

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

function isApiPath(url) {
  const p = (url || '/').split('?')[0];
  return p === '/api' || p.startsWith('/api/') || p === '/socket.io' || p.startsWith('/socket.io/');
}

function proxyToApi(req, res) {
  const headers = { ...req.headers, host: `${API_HOST}:${API_PORT}` };
  const upstream = http.request(
    { host: API_HOST, port: API_PORT, path: req.url, method: req.method, headers },
    (upRes) => {
      res.writeHead(upRes.statusCode || 502, upRes.headers);
      upRes.pipe(res);
    }
  );
  upstream.on('error', () => {
    if (!res.headersSent) res.writeHead(502, { 'Content-Type': 'text/plain; charset=utf-8' });
    res.end('Bad Gateway: API server not reachable on port ' + API_PORT);
  });
  req.pipe(upstream);
}

const server = http.createServer((req, res) => {
  if (isApiPath(req.url)) return proxyToApi(req, res);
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

// WebSocket upgrades (Socket.IO polling falls back to HTTP, but a real
// WebSocket upgrade must also reach the backend when sharing this port).
server.on('upgrade', (req, socket, head) => {
  if (!isApiPath(req.url)) return socket.destroy();
  const upstream = http.request({
    host: API_HOST,
    port: API_PORT,
    path: req.url,
    method: req.method,
    headers: { ...req.headers, host: `${API_HOST}:${API_PORT}` },
  });
  upstream.on('upgrade', (upRes, upSocket, upHead) => {
    socket.write(`HTTP/${upRes.httpVersion} ${upRes.statusCode} ${upRes.statusMessage}\r\n`);
    const raw = upRes.rawHeaders || [];
    for (let i = 0; i < raw.length; i += 2) socket.write(`${raw[i]}: ${raw[i + 1]}\r\n`);
    socket.write('\r\n');
    if (upHead && upHead.length) upSocket.unshift(upHead);
    upSocket.pipe(socket).pipe(upSocket);
    socket.on('error', () => upSocket.destroy());
    upSocket.on('error', () => socket.destroy());
  });
  upstream.on('response', (upRes) => {
    socket.write(`HTTP/${upRes.httpVersion} ${upRes.statusCode} ${upRes.statusMessage}\r\n`);
    const raw = upRes.rawHeaders || [];
    for (let i = 0; i < raw.length; i += 2) socket.write(`${raw[i]}: ${raw[i + 1]}\r\n`);
    socket.write('\r\n');
    upRes.pipe(socket);
  });
  upstream.on('error', () => socket.destroy());
  if (head && head.length) upstream.write(head);
  upstream.end();
});

server.listen(PORT, HOST, () => {
  console.log(`IIUC client (static frontend) on http://${HOST}:${PORT}  (API proxied from http://${API_HOST}:${API_PORT})`);
});

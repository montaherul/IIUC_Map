const path = require('path');
const fs = require('fs');
const http = require('http');
const express = require('express');
const session = require('express-session');
const SQLiteStore = require('connect-sqlite3')(session);
const helmet = require('helmet');
const rateLimit = require('express-rate-limit');
const { Server } = require('socket.io');

const config = require('./config/env');
const { toPublicTileConfig } = require('./config/mapTiles');
const { migrate } = require('./db/migrate');
const { attachUser, csrfGuard } = require('./middleware/auth');
const { fail, ok } = require('./utils/http');
const healthRoutes = require('./routes/health');
const authRoutes = require('./modules/auth/routes');
const campusRoutes = require('./modules/campus/routes');
const categoryRoutes = require('./modules/categories/routes');
const markerRoutes = require('./modules/markers/routes');
const locationRoutes = require('./modules/locations/routes');
const adminRoutes = require('./modules/admin/routes');
const auditRoutes = require('./modules/audit/routes');
const mapRoutes = require('./modules/map/routes');
const { router: noticesRoutes, adminRouter: noticesAdminRoutes } = require('./modules/notices/routes');
const locationService = require('./modules/locations/service');
const { emitLocationRemoved } = require('./modules/locations/delivery');
const { registerSockets } = require('./sockets');

function createSessionStore() {
  return new SQLiteStore({ db: path.basename(config.sessionDbPath), dir: path.dirname(config.sessionDbPath) });
}

function createServerApp({ sessionStore } = {}) {
  fs.mkdirSync(path.dirname(config.sessionDbPath), { recursive: true });
  const app = express();
  const server = http.createServer(app);
  const io = new Server(server, { cors: { origin: config.corsOrigins, credentials: true } });
  app.set('io', io);

  if (config.trustProxy) app.set('trust proxy', 1);
  // OSM tile servers reject tile requests that arrive without a Referer. Helmet's
  // default `no-referrer` policy removed it from every cross-origin tile request,
  // producing the "Access blocked" tiles. Keep CSRF protections, but send the
  // origin on cross-origin requests so the browser's normal Referer is preserved.
  app.use(helmet({
    contentSecurityPolicy: false,
    referrerPolicy: { policy: config.tiles.referrerPolicy },
  }));

  // Split deployment: the Vercel-hosted pages call this API cross-origin with
  // credentials. Only configured origins receive CORS headers; unknown origins
  // are left to the browser's default block. Preflight never needs a session.
  const allowedOrigins = new Set(config.corsOrigins);
  app.use((req, res, next) => {
    const origin = req.get('Origin');
    if (origin && allowedOrigins.has(origin)) {
      res.setHeader('Access-Control-Allow-Origin', origin);
      res.setHeader('Vary', 'Origin');
      res.setHeader('Access-Control-Allow-Credentials', 'true');
      res.setHeader('Access-Control-Allow-Methods', 'GET,POST,PUT,PATCH,DELETE,OPTIONS');
      res.setHeader('Access-Control-Allow-Headers', 'Content-Type, X-Requested-With, Accept');
      res.setHeader('Access-Control-Max-Age', '600');
    }
    if (req.method === 'OPTIONS') return res.sendStatus(204);
    return next();
  });

  app.use(express.json({ limit: '100kb' }));
  app.use(express.urlencoded({ extended: false }));

  const sessionMiddleware = session({
    name: config.sessionCookie.name,
    store: sessionStore || createSessionStore(),
    secret: config.sessionSecret,
    resave: false,
    saveUninitialized: false,
    cookie: {
      httpOnly: true,
      sameSite: config.sessionCookie.sameSite,
      secure: config.sessionCookie.secure,
      domain: config.sessionCookie.domain,
      maxAge: 1000 * 60 * 60 * 8,
    },
  });

  app.use(sessionMiddleware);
  app.use(attachUser);

  const authLimiter = rateLimit({
    windowMs: 15 * 60_000,
    limit: 30,
    standardHeaders: true,
    legacyHeaders: false,
    message: { ok: false, error: { code: 'RATE_LIMITED', message: 'Too many requests. Try again later.' } },
  });
  app.use('/api', rateLimit({ windowMs: 60_000, limit: 300, standardHeaders: true, legacyHeaders: false }));
  app.use('/api', csrfGuard);
  app.use('/api/v1/auth/login', authLimiter);
  app.use('/api/v1/auth/register', authLimiter);

  app.get('/api/v1/config/public', (_req, res) => ok(res, {
    appName: config.appName,
    registrationEnabled: !!config.registrationEnabled,
    features: {
      publicMapPreview: true,
      registrationApproval: true,
      selectedAudience: true,
      pauseResume: true,
      staleAfterMs: locationService.STALE_AFTER_MS,
      map3d: true,
      mapSearch: true,
    },
    tiles: toPublicTileConfig(config.tiles),
  }));

  app.use('/api/v1', healthRoutes);
  app.use('/api/v1/auth', authRoutes);
  app.use('/api/v1/campus', campusRoutes);
  app.use('/api/v1/categories', categoryRoutes);
  app.use('/api/v1/markers', markerRoutes);
  app.use('/api/v1/location', locationRoutes);
  app.use('/api/v1/admin', adminRoutes);
  app.use('/api/v1/audit', auditRoutes);
  app.use('/api/v1/map', mapRoutes);
  app.use('/api/v1/notices', noticesRoutes);
  app.use('/api/v1/admin/notices', noticesAdminRoutes);

  // Page routes are registered below BEFORE the static mount so that
  // explicit clean routes (notably `/`) are not shadowed by files in
  // public/ (e.g. the public/index.html redirect stub).

  // Page navigations redirect (HTML UX), while the API keeps returning JSON
  // 401/403 so tests and clients get structured errors.
  function pageRequireAuth(req, res, next) {
    if (!req.user) return res.redirect(302, '/login?reason=session');
    return next();
  }
  function pageRequireAdmin(req, res, next) {
    if (!req.user) return res.redirect(302, '/login?reason=session');
    if (req.user.role !== 'admin') return res.redirect(302, '/map');
    return next();
  }

  app.get('/', (_req, res) => res.sendFile(path.join(config.root, 'public', 'pages', 'index.html')));
  app.get('/login', (_req, res) => res.sendFile(path.join(config.root, 'public', 'pages', 'login.html')));
  app.get('/register', (_req, res) => {
    if (!config.registrationEnabled) return res.redirect('/login?registration=disabled');
    return res.sendFile(path.join(config.root, 'public', 'pages', 'register.html'));
  });
  app.get('/map', (_req, res) => res.sendFile(path.join(config.root, 'public', 'pages', 'map.html')));
  app.get('/map3d', (_req, res) => res.sendFile(path.join(config.root, 'public', 'pages', 'map3d.html')));
  app.get('/explore', (_req, res) => res.sendFile(path.join(config.root, 'public', 'pages', 'map3d.html')));
  app.get('/dashboard', (_req, res) => res.sendFile(path.join(config.root, 'public', 'pages', 'dashboard.html')));
  app.get('/live-location', (_req, res) => res.sendFile(path.join(config.root, 'public', 'pages', 'live-location.html')));
  app.get('/profile', (_req, res) => res.sendFile(path.join(config.root, 'public', 'pages', 'profile.html')));
  app.get('/settings', (_req, res) => res.sendFile(path.join(config.root, 'public', 'pages', 'settings.html')));
  const adminPages = ['dashboard', 'users', 'campus', 'markers', 'categories', 'locations', 'logs', 'settings', 'system-health', 'notices'];
  adminPages.forEach((page) => {
    app.get(`/admin/${page}`, pageRequireAdmin, (_req, res) => {
      res.sendFile(path.join(config.root, 'public', 'pages', 'admin', `${page}.html`));
    });
  });

  app.use(express.static(path.join(config.root, 'public')));

  app.use((req, res) => fail(res, 404, 'NOT_FOUND', `No route: ${req.method} ${req.path}`));
  app.use((err, _req, res, _next) => {
    console.error(err);
    fail(res, err.status || 500, err.code || 'INTERNAL', config.nodeEnv === 'development' ? err.message : 'Internal server error');
  });

  registerSockets(io, sessionMiddleware);

  // Sweep stale/expired points and notify every client so markers disappear
  // everywhere even when a sharer's browser closes without calling stop.
  const staleSweep = setInterval(async () => {
    try {
      const userIds = await locationService.sweepStale();
      for (const userId of userIds) emitLocationRemoved(io, userId, 'stale');
    } catch (err) {
      console.error('[stale-sweep]', err && err.message ? err.message : err);
    }
  }, config.staleSweepMs);
  if (typeof staleSweep.unref === 'function') staleSweep.unref();
  server.on('close', () => clearInterval(staleSweep));

  return { app, server, io, sessionMiddleware };
}

async function main() {
  await migrate();
  const { server } = createServerApp();
  server.listen(config.port, config.host, () => {
    console.log(`IIUC Live Campus Map listening on http://${config.host}:${config.port}`);
  });
}

if (require.main === module) {
  main().catch((err) => {
    console.error('Fatal startup error', err);
    process.exit(1);
  });
}

module.exports = { createServerApp, main };

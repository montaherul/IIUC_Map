(function () {
  const state = { config: null, user: null, socket: null };
  const runtime = window.IIUC_RUNTIME_CONFIG || {};
  const API_BASE = String(runtime.apiBaseUrl || window.IIUC_API_BASE || '').replace(/\/$/, '');
  const SOCKET_URL = String(runtime.socketUrl || window.IIUC_SOCKET_URL || API_BASE || '').replace(/\/$/, '');
  const BASE_PATH = String(runtime.basePath || window.IIUC_BASE_PATH || '').replace(/\/$/, '');

  function apiUrl(path) {
    if (/^https?:\/\//i.test(path)) return path;
    const clean = String(path || '');
    const normalized = clean.startsWith('/') ? clean : `/${clean}`;
    // API_BASE set => external backend. Otherwise keep same-origin, but include
    // the GitHub Pages project base path for bundled static JSON.
    return `${API_BASE || BASE_PATH}${normalized}`;
  }

  function appUrl(path) {
    const p = String(path || '/');
    if (/^https?:\/\//i.test(p)) return p;
    const clean = p.startsWith('/') ? p : `/${p}`;
    return `${BASE_PATH}${clean}` || clean;
  }

  function routePath() {
    let p = window.location.pathname || '/';
    if (BASE_PATH && p.startsWith(BASE_PATH)) p = p.slice(BASE_PATH.length) || '/';
    p = p.replace(/\/index\.html$/i, '/').replace(/\.html$/i, '');
    if (p.length > 1) p = p.replace(/\/$/, '');
    return p || '/';
  }

  function isCrossOriginApi() {
    if (!API_BASE) return false;
    try { return new URL(API_BASE, window.location.href).origin !== window.location.origin; }
    catch (_) { return false; }
  }

  function socketUrl() { return SOCKET_URL || undefined; }

  function $(sel, root) { return (root || document).querySelector(sel); }
  function $$(sel, root) { return Array.from((root || document).querySelectorAll(sel)); }
  function esc(s) {
    return String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
  }

  function formObject(form) {
    const fd = new FormData(form);
    const out = {};
    for (const [k, v] of fd.entries()) {
      if (out[k] !== undefined) out[k] = [].concat(out[k], v);
      else out[k] = v;
    }
    return out;
  }

  function noticeHtml(type, message, opts) {
    if (!message) return '';
    const busy = opts && opts.loading ? '<span class="spinner" aria-hidden="true"></span>' : '';
    return `<div class="notice ${esc(type || 'info')}" role="${type === 'error' ? 'alert' : 'status'}" aria-live="polite">${busy}<span>${esc(message)}</span></div>`;
  }
  function setNotice(el, type, message, opts) {
    if (!el) return;
    el.innerHTML = noticeHtml(type, message, opts);
  }
  function setLoading(el, message) { setNotice(el, 'info', message || 'Loading…', { loading: true }); }

  async function api(path, opts) {
    opts = opts || {};
    const method = (opts.method || 'GET').toUpperCase();
    const headers = { 'X-Requested-With': 'fetch', ...(opts.headers || {}) };
    const hasBody = opts.body != null;
    if (hasBody && !(opts.body instanceof FormData) && !headers['Content-Type']) headers['Content-Type'] = 'application/json';
    // Same-origin deployments keep "same-origin" cookies; a split deployment
    // (static pages on Vercel, API elsewhere) must send credentials cross-site.
    const credentials = isCrossOriginApi() ? 'include' : 'same-origin';
    const res = await fetch(apiUrl(path), { credentials, ...opts, method, headers });
    let data = {};
    try { data = await res.json(); } catch (_) {}
    if (res.status === 401 || data.error?.code === 'UNAUTHORIZED') {
      const here = routePath();
      if (!opts.noRedirectOnAuth && !/^\/(login|register|\/?$)/.test(here)) {
        window.location.href = appUrl(`/login?next=${encodeURIComponent(here + window.location.search)}&reason=session`);
        throw Object.assign(new Error('Session expired'), { data, status: res.status, handled: true });
      }
    }
    if (!res.ok || data.ok === false) {
      const err = new Error(data.error?.message || `Request failed (${res.status})`);
      err.data = data; err.status = res.status;
      throw err;
    }
    return data;
  }

  async function loadConfig() {
    if (state.config) return state.config;
    try { state.config = (await api('/api/v1/config/public')).data; }
    catch (_) { state.config = { appName: 'IIUC Live Campus Map', registrationEnabled: true, features: {} }; }
    return state.config;
  }

  async function loadSession() {
    try { state.user = (await api('/api/v1/auth/me', { noRedirectOnAuth: true })).data.user; }
    catch (_) { state.user = null; }
    return state.user;
  }

  function roleHome(user) {
    if (!user) return '/login';
    if (user.role === 'admin') return '/admin/dashboard';
    return '/dashboard';
  }

  function navItems(user, cfg) {
    const publicItems = [
      { href: '/', label: 'Home' },
      { href: '/map', label: 'Map' },
      { href: '/map3d', label: '3D Map' },
    ];
    if (!user) {
      publicItems.push({ href: '/login', label: 'Login' });
      if (cfg?.registrationEnabled !== false) publicItems.push({ href: '/register', label: 'Register' });
      return publicItems;
    }
    const items = [
      { href: roleHome(user), label: user.role === 'admin' ? 'Admin Dashboard' : 'Dashboard' },
      { href: '/map', label: 'Map' },
      { href: '/map3d', label: '3D Map' },
      { href: '/live-location', label: 'Live Location' },
      { href: '/profile', label: 'Profile' },
      { href: '/settings', label: 'Settings' },
    ];
    return items;
  }

  function updateBadges() {
    const online = $('#badge-online');
    if (online) {
      online.className = `badge ${navigator.onLine ? 'ok' : 'err'}`;
      online.textContent = navigator.onLine ? 'Online' : 'Offline';
    }
    const session = $('#badge-session');
    if (session) {
      session.className = `badge ${state.user ? 'ok' : 'warn'}`;
      session.textContent = state.user ? `${state.user.display_name} (${state.user.role})` : 'Not signed in';
    }
    const socket = $('#badge-socket');
    if (socket) {
      if (!state.user) { socket.className = 'badge'; socket.textContent = 'Socket: idle'; }
      else if (state.socket?.connected) { socket.className = 'badge ok'; socket.textContent = 'Socket: connected'; }
      else if (state.socket) { socket.className = 'badge warn'; socket.textContent = 'Socket: connecting'; }
      else { socket.className = 'badge'; socket.textContent = 'Socket: not started'; }
    }
  }

  async function logout() {
    try { await api('/api/v1/auth/logout', { method: 'POST' }); } catch (_) {}
    window.location.href = appUrl('/');
  }

  async function renderShell(opts) {
    opts = opts || {};
    const cfg = await loadConfig();
    if (opts.publicOnly) state.user = null; else await loadSession();
    const here = routePath();
    if (opts.requireAuth && !state.user) {
      window.location.href = appUrl(`/login?next=${encodeURIComponent(here + window.location.search)}&reason=auth`);
      return { redirected: true };
    }
    if (opts.roles && state.user && !opts.roles.includes(state.user.role)) {
      const main = $('[data-main]') || $('main');
      if (main) main.innerHTML = `<div class="card"><h2>Access denied</h2><p class="muted">Your role does not have access to this page.</p><p><a href="${esc(appUrl(roleHome(state.user)))}">Go to your dashboard</a></p></div>`;
      return { denied: true };
    }

    document.title = document.title.includes(cfg.appName) ? document.title : `${document.title} - ${cfg.appName}`;
    const appName = $('#app-name'); if (appName) appName.textContent = cfg.appName;
    $$('[data-app-name]').forEach((el) => { el.textContent = cfg.appName; });

    const nav = $('#app-nav') || $('header nav.row') || $('header nav');
    if (nav) {
      const items = navItems(state.user, cfg);
      const current = here;
      const logoutBtn = state.user ? `<button type="button" class="secondary" data-logout>Logout</button>` : '';
      nav.innerHTML = items.map((i) => `<a href="${esc(appUrl(i.href))}"${(i.href.replace(/\/$/, '') || '/') === current ? ' aria-current="page"' : ''}>${esc(i.label)}</a>`).join('') + logoutBtn;
      nav.querySelector('[data-logout]')?.addEventListener('click', logout);
    }

    const side = $('#side-nav') || $('#sideNav');
    if (side && state.user) {
      const items = navItems(state.user, cfg);
      const current = here;
      side.innerHTML = items.map((i) => `<a href="${esc(appUrl(i.href))}"${(i.href.replace(/\/$/, '') || '/') === current ? ' aria-current="page"' : ''}>${esc(i.label)}</a>`).join('');
    }

    // Static GitHub Pages uses .html files; rewrite root-relative links so the
    // same markup works on both the Express server and a project Pages site.
    if (BASE_PATH) {
      $$('a[href^="/"]').forEach((a) => {
        const href = a.getAttribute('href') || '';
        if (href.startsWith(BASE_PATH + '/') || href === BASE_PATH) return;
        a.setAttribute('href', appUrl(href));
      });
    }

    // Every page gets the standard footer unless it already has one
    // (admin pages use .admin-footer; the fullscreen 3D explorer uses
    // its rail footer inside .app-frame instead).
    if (!document.querySelector('footer') && !document.querySelector('.app-frame')) {
      const footer = document.createElement('footer');
      footer.className = 'app-footer';
      footer.innerHTML = `<span>&copy; <span data-app-name>${esc(cfg.appName)}</span></span><span>Base map data &copy; OpenStreetMap contributors.</span>`;
      document.body.appendChild(footer);
    }

    updateBadges();
    window.addEventListener('online', updateBadges);
    window.addEventListener('offline', updateBadges);
    return { config: cfg, user: state.user };
  }

  function connectSocket(onUpdate) {
    if (!window.io || !state.user) { updateBadges(); return null; }
    if (state.socket) return state.socket;
    const socketOpts = { withCredentials: true, reconnectionAttempts: 8, timeout: 10000 };
    const socket = SOCKET_URL ? window.io(SOCKET_URL, socketOpts) : window.io(socketOpts);
    state.socket = socket;
    socket.on('connect', updateBadges);
    socket.on('disconnect', updateBadges);
    socket.on('connect_error', () => { updateBadges(); onUpdate?.('error'); });
    socket.on('location:updated', () => onUpdate?.('location'));
    socket.on('location:removed', () => onUpdate?.('location'));
    updateBadges();
    return socket;
  }

  window.IIUC = {
    $, $$, esc, api, apiUrl, appUrl, routePath, basePath: BASE_PATH,
    isCrossOriginApi, socketUrl, formObject, setNotice, noticeHtml,
    setLoading, loadConfig, loadSession, renderShell, roleHome, logout, connectSocket, state,
  };
  window.api = api; window.$ = $; window.esc = esc; // compatibility for existing pages
})();

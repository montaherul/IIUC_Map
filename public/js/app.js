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

  // --- Theme (Light / Dark / System) ---
  const THEME_STORAGE_KEY = 'iiuc-theme';
  const THEME_MODES = ['light', 'dark', 'system'];
  let themeMqWired = false;

  function getTheme() {
    try {
      const t = localStorage.getItem(THEME_STORAGE_KEY);
      return THEME_MODES.includes(t) ? t : 'system';
    } catch (_) { return 'system'; }
  }

  function resolveTheme(mode) {
    const m = THEME_MODES.includes(mode) ? mode : getTheme();
    if (m !== 'system') return m;
    try {
      return window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
    } catch (_) { return 'dark'; }
  }

  function themeModeLabel(mode) {
    return mode === 'light' ? 'Light' : mode === 'dark' ? 'Dark' : 'System';
  }

  function updateThemeToggleLabel(mode, effective) {
    try {
      if (typeof document === 'undefined' || typeof document.getElementById !== 'function') return;
      const btn = document.getElementById('themeToggle');
      if (!btn) return;
      const m = THEME_MODES.includes(mode) ? mode : getTheme();
      const label = themeModeLabel(m);
      btn.textContent = label;
      if (typeof btn.setAttribute === 'function') btn.setAttribute('aria-label', `Theme: ${label} (click to change)`);
      if (btn.dataset) {
        btn.dataset.themeMode = m;
        if (effective) btn.dataset.themeEffective = effective;
      }
    } catch (_) {}
  }

  function applyTheme(mode) {
    const hasMode = THEME_MODES.includes(mode);
    const m = hasMode ? mode : getTheme();
    if (hasMode) { try { localStorage.setItem(THEME_STORAGE_KEY, m); } catch (_) {} }
    const effective = resolveTheme(m);
    try {
      document.documentElement.dataset.theme = effective;
      document.documentElement.style.colorScheme = effective;
    } catch (_) {}
    try {
      let meta = typeof document.querySelector === 'function' ? document.querySelector('meta[name="theme-color"]') : null;
      if (!meta && document.head && typeof document.createElement === 'function') {
        meta = document.createElement('meta');
        meta.setAttribute('name', 'theme-color');
        document.head.appendChild(meta);
      }
      if (meta && typeof meta.setAttribute === 'function') {
        meta.setAttribute('content', effective === 'light' ? '#F5F7F5' : '#0E1512');
      }
    } catch (_) {}
    updateThemeToggleLabel(m, effective);
    try {
      if (typeof CustomEvent !== 'undefined' && typeof window.dispatchEvent === 'function') {
        window.dispatchEvent(new CustomEvent('iiuc-themechange', { detail: { mode: m, effective } }));
      }
    } catch (_) {}
    return effective;
  }

  function injectThemeToggle() {
    try {
      const existing = document.getElementById('themeToggle');
      if (existing) {
        updateThemeToggleLabel(getTheme(), document.documentElement?.dataset?.theme);
        return existing;
      }
      const header = document.querySelector('header');
      if (!header) return null;
      const btn = document.createElement('button');
      btn.id = 'themeToggle';
      btn.type = 'button';
      btn.className = 'theme-toggle';
      btn.setAttribute('aria-label', 'Theme: System (click to change)');
      btn.textContent = 'System';
      btn.addEventListener('click', () => {
        const cur = getTheme();
        const next = cur === 'light' ? 'dark' : cur === 'dark' ? 'system' : 'light';
        applyTheme(next);
      });
      const nav = document.getElementById('app-nav') || header.querySelector('nav') || header;
      nav.appendChild(btn);
      updateThemeToggleLabel(getTheme(), document.documentElement?.dataset?.theme);
      return btn;
    } catch (_) { return null; }
  }

  function wireSystemThemeListener() {
    if (themeMqWired) return;
    themeMqWired = true;
    try {
      const mq = window.matchMedia('(prefers-color-scheme: dark)');
      if (!mq) return;
      const onChange = () => {
        if (getTheme() === 'system') applyTheme('system');
        else updateThemeToggleLabel(getTheme(), document.documentElement?.dataset?.theme);
      };
      if (typeof mq.addEventListener === 'function') mq.addEventListener('change', onChange);
      else if (typeof mq.addListener === 'function') mq.addListener(onChange);
    } catch (_) {}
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
    // Optional per-call timeout (opts.timeoutMs): abort a stalled fetch so a
    // hung proxy/network cannot block page init forever. Unset => no change.
    const timeoutMs = opts.timeoutMs;
    const externalSignal = opts.signal || null;
    let controller = null;
    let timer = null;
    let signal = externalSignal;
    if (typeof timeoutMs === 'number' && Number.isFinite(timeoutMs) && timeoutMs > 0) {
      controller = new AbortController();
      signal = controller.signal;
      if (externalSignal) {
        if (externalSignal.aborted) controller.abort();
        else if (typeof externalSignal.addEventListener === 'function') {
          externalSignal.addEventListener('abort', () => controller.abort(), { once: true });
        }
      }
      timer = setTimeout(() => controller.abort(), timeoutMs);
    }
    const fetchOpts = { ...opts };
    delete fetchOpts.timeoutMs;
    if (signal) fetchOpts.signal = signal;
    try {
      const res = await fetch(apiUrl(path), { credentials, ...fetchOpts, method, headers });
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
    } finally {
      if (timer) clearTimeout(timer);
    }
  }

  async function loadConfig() {
    if (state.config) return state.config;
    try { state.config = (await api('/api/v1/config/public', { timeoutMs: 8000 })).data; }
    catch (_) { state.config = { appName: 'IIUC Live Campus Map', registrationEnabled: true, features: {} }; }
    return state.config;
  }

  async function loadSession() {
    try { state.user = (await api('/api/v1/auth/me', { noRedirectOnAuth: true, timeoutMs: 8000 })).data.user; }
    catch (_) { state.user = null; }
    return state.user;
  }

  function roleHome(user) {
    if (!user) return '/login';
    if (user.role === 'admin') return '/admin/dashboard';
    return '/dashboard';
  }

  function humanTime(isoOrMs) {
    if (isoOrMs == null || isoOrMs === '') return '';
    const value = typeof isoOrMs === 'string' && /^-?\d+(\.\d+)?$/.test(isoOrMs.trim())
      ? Number(isoOrMs)
      : isoOrMs;
    const date = value instanceof Date ? value : new Date(value);
    if (Number.isNaN(date.getTime())) return '';
    try {
      return date.toLocaleTimeString('en-US', { hour: 'numeric', minute: '2-digit' });
    } catch (_) {
      return '';
    }
  }

  function relativeTime(isoOrMs) {
    if (isoOrMs == null || isoOrMs === '') return '';
    const value = typeof isoOrMs === 'string' && /^-?\d+(\.\d+)?$/.test(isoOrMs.trim())
      ? Number(isoOrMs)
      : isoOrMs;
    const date = value instanceof Date ? value : new Date(value);
    if (Number.isNaN(date.getTime())) return humanTime(isoOrMs);
    const diff = Date.now() - date.getTime();
    if (diff < 60000) return 'just now';
    const minutes = Math.floor(diff / 60000);
    if (minutes < 60) return `${minutes}m ago`;
    const hours = Math.floor(minutes / 60);
    if (hours < 24) return `${hours}h ago`;
    const days = Math.floor(hours / 24);
    if (days < 7) return `${days}d ago`;
    return humanTime(date);
  }

  function navItems(user, cfg) {
    const publicItems = [
      { href: '/', label: 'Home' },
      { href: '/map', label: 'Map' },
      { href: '/map3d', label: '3D Map' },
    ];
    if (!user) {
      publicItems.push({ href: '/login', label: 'Login' });
      if (cfg?.registrationEnabled !== false) publicItems.push({ href: '/register', label: 'Request account' });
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

  function navGroups(user, opts) {
    const adminArea = !!(opts && opts.adminArea);
    if (!user) {
      return [{ label: 'Main', items: [
        { href: '/', label: 'Home' },
        { href: '/map', label: 'Map' },
        { href: '/map3d', label: '3D Map' },
      ] }];
    }
    if (user.role === 'admin') {
      if (adminArea) {
        return [
          { label: 'Admin', items: [
            { href: '/admin/dashboard', label: 'Dashboard' },
            { href: '/admin/users', label: 'Users' },
            { href: '/admin/notices', label: 'Notices' },
            { href: '/admin/campus', label: 'Campus' },
            { href: '/admin/markers', label: 'Markers' },
            { href: '/admin/categories', label: 'Categories' },
            { href: '/admin/locations', label: 'Locations' },
            { href: '/admin/logs', label: 'Logs' },
            { href: '/admin/settings', label: 'Site settings' },
            { href: '/admin/system-health', label: 'System health' },
          ] },
          { label: 'App', items: [
            { href: '/map', label: 'Map' },
            { href: '/map3d', label: '3D Map' },
            { href: '/live-location', label: 'Live Location' },
            { href: '/profile', label: 'Profile' },
          ] },
        ];
      }
      return [
        { label: 'Main', items: [
          { href: '/dashboard', label: 'Dashboard' },
          { href: '/map', label: 'Map' },
          { href: '/map3d', label: '3D Map' },
          { href: '/live-location', label: 'Live Location' },
        ] },
        { label: 'Account', items: [
          { href: '/profile', label: 'Profile' },
        ] },
        { label: 'Admin', items: [
          { href: '/admin/dashboard', label: 'Admin console' },
        ] },
      ];
    }
    return [
      { label: 'Main', items: [
        { href: '/dashboard', label: 'Dashboard' },
        { href: '/map', label: 'Map' },
        { href: '/map3d', label: '3D Map' },
        { href: '/live-location', label: 'Live Location' },
      ] },
      { label: 'Account', items: [
        { href: '/profile', label: 'Profile' },
      ] },
    ];
  }

  function navLinkHtml(item, current) {
    const active = (item.href.replace(/\/$/, '') || '/') === current ? ' aria-current="page"' : '';
    return `<a href="${esc(appUrl(item.href))}"${active}>${esc(item.label)}</a>`;
  }

  function wireShellDrawer(container) {
    if ($('#shellMenuBtn')) return;
    const host = $('header') || $('[data-main]') || $('main');
    if (!host || !container) return;
    if (!container.id) container.id = 'side-nav';
    const btn = document.createElement('button');
    btn.id = 'shellMenuBtn';
    btn.type = 'button';
    btn.className = 'shell-menu-btn';
    btn.setAttribute('aria-label', 'Open navigation');
    btn.setAttribute('aria-expanded', 'false');
    btn.setAttribute('aria-controls', container.id);
    btn.textContent = 'Menu';
    host.prepend(btn);
    let overlay = $('.shell-overlay');
    if (!overlay) {
      overlay = document.createElement('div');
      overlay.className = 'shell-overlay';
      overlay.setAttribute('aria-hidden', 'true');
      document.body.appendChild(overlay);
    }
    const setOpen = (open) => {
      document.body.classList.toggle('shell-open', open);
      btn.setAttribute('aria-expanded', String(open));
      btn.setAttribute('aria-label', open ? 'Close navigation' : 'Open navigation');
      if (open) container.querySelector('a')?.focus();
      else btn.focus();
    };
    btn.addEventListener('click', () => setOpen(!document.body.classList.contains('shell-open')));
    overlay.addEventListener('click', () => setOpen(false));
    document.addEventListener('keydown', (e) => {
      if (e.key === 'Escape' && document.body.classList.contains('shell-open')) setOpen(false);
    });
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
    applyTheme();
    wireSystemThemeListener();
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

    // Shell variant: explicit opts.shell wins; otherwise app when signed in.
    // Legacy .app-frame pages (fullscreen 3D) skip badge injection and the
    // bottom nav; the 3D page now uses the standard dashboard shell, so
    // this only matters if an old .app-frame element ever reappears.
    let shell = (opts.shell === 'public' || opts.shell === 'app')
      ? opts.shell
      : (state.user ? 'app' : 'public');
    const isAppFrame = !!document.querySelector('.app-frame');

    const appNav = $('#app-nav');
    const fallbackNav = $('header nav.row') || $('header nav');
    if (shell === 'app' && state.user) {
      // App topbar shows the user menu; page sidebars/bottom nav own
      // navigation. Fallback navs without #app-nav are page-owned
      // (e.g. /map's own #logout) and are left untouched.
      if (appNav) {
        const adminArea = here.startsWith('/admin');
        const adminLink = (state.user.role === 'admin' && !adminArea)
          ? `<a href="${esc(appUrl('/admin/dashboard'))}" role="menuitem">Admin console</a>` : '';
        appNav.innerHTML = `<div class="user-menu-wrap"><button type="button" class="user-menu-btn" aria-haspopup="menu" aria-expanded="false">${esc(state.user.display_name || '')} (${esc(state.user.role || '')})</button><div class="user-menu" role="menu" hidden><a href="${esc(appUrl('/profile'))}" role="menuitem">Profile</a>${adminLink}<button type="button" role="menuitem" data-logout>Sign out</button></div></div>`;
        const menuBtn = appNav.querySelector('.user-menu-btn');
        const menu = appNav.querySelector('.user-menu');
        if (menuBtn && menu) {
          const closeMenu = () => { menu.hidden = true; menuBtn.setAttribute('aria-expanded', 'false'); };
          const openMenu = () => { menu.hidden = false; menuBtn.setAttribute('aria-expanded', 'true'); };
          menuBtn.addEventListener('click', () => (menu.hidden ? openMenu() : closeMenu()));
          menuBtn.addEventListener('keydown', (e) => {
            if (e.key === 'Escape' && !menu.hidden) { closeMenu(); menuBtn.focus(); }
          });
          menu.addEventListener('keydown', (e) => {
            if (e.key === 'Escape') { closeMenu(); menuBtn.focus(); }
          });
          document.addEventListener('click', (e) => {
            const wrap = appNav.querySelector('.user-menu-wrap');
            if (!menu.hidden && wrap && !wrap.contains(e.target)) closeMenu();
          });
          document.addEventListener('keydown', (e) => {
            if (e.key === 'Escape' && !menu.hidden) { closeMenu(); menuBtn.focus(); }
          });
          appNav.querySelector('[data-logout]')?.addEventListener('click', logout);
        }
      }
    } else {
      const nav = appNav || fallbackNav;
      if (nav) {
        let items;
        if (!state.user) {
          items = navItems(null, cfg);
        } else {
          items = [
            { href: roleHome(state.user), label: state.user.role === 'admin' ? 'Admin Dashboard' : 'Dashboard' },
            { href: '/map', label: 'Map' },
            { href: '/map3d', label: '3D Map' },
          ];
        }
        const logoutBtn = state.user ? `<button type="button" class="secondary" data-logout>Logout</button>` : '';
        nav.innerHTML = items.map((i) => navLinkHtml(i, here)).join('') + logoutBtn;
        nav.querySelector('[data-logout]')?.addEventListener('click', logout);
      }
    }

    injectThemeToggle();

    const side = $('#side-nav') || $('#sideNav') || $('[data-shell-sidebar]');
    if (shell === 'app' && state.user && side) {
      side.innerHTML = navGroups(state.user, { adminArea: here.startsWith('/admin') }).map((g) =>
        `<div class="nav-group-label">${esc(g.label)}</div>` + g.items.map((i) => navLinkHtml(i, here)).join('')
      ).join('');
    }
    if (shell === 'app' && side) wireShellDrawer(side);

    if (shell === 'app' && state.user && !isAppFrame) {
      if (!document.querySelector('.shell-bottom-nav')) {
        const bottomItems = [
          { href: '/dashboard', label: 'Dashboard' },
          { href: '/map', label: 'Map' },
          { href: '/map3d', label: '3D Map' },
          { href: '/live-location', label: 'Live Location' },
          { href: '/profile', label: 'Profile' },
        ];
        const bottomNav = document.createElement('nav');
        bottomNav.className = 'shell-bottom-nav';
        bottomNav.setAttribute('aria-label', 'Primary mobile');
        bottomNav.innerHTML = bottomItems.map((i) => navLinkHtml(i, here)).join('');
        document.body.appendChild(bottomNav);
      }
      document.body.classList.add('has-bottom-nav');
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
    document.documentElement.classList.remove('shell-loading');
    return { config: cfg, user: state.user, shell };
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

  function toast(message, type) {
    const kind = ['success', 'error', 'info'].includes(type) ? type : 'info';
    let stack = $('.toast-stack');
    if (!stack) {
      stack = document.createElement('div');
      stack.className = 'toast-stack';
      stack.setAttribute('role', 'status');
      stack.setAttribute('aria-live', 'polite');
      document.body.appendChild(stack);
    }
    const el = document.createElement('div');
    el.className = `toast toast-${kind}`;
    el.textContent = String(message ?? '');
    el.setAttribute('role', kind === 'error' ? 'alert' : 'status');
    const dismiss = () => el.remove();
    el.addEventListener('click', dismiss);
    stack.appendChild(el);
    setTimeout(dismiss, 4500);
    return el;
  }

  function confirmAction(message, confirmLabel) {
    return new Promise((resolve) => {
      const previouslyFocused = document.activeElement;
      const backdrop = document.createElement('div');
      backdrop.className = 'modal-backdrop';
      const dialog = document.createElement('div');
      dialog.className = 'confirm-dialog';
      dialog.setAttribute('role', 'dialog');
      dialog.setAttribute('aria-modal', 'true');
      const text = String(message ?? '');
      dialog.setAttribute('aria-label', text || 'Please confirm');
      const p = document.createElement('p');
      p.textContent = text;
      const actions = document.createElement('div');
      actions.className = 'confirm-actions';
      const cancelBtn = document.createElement('button');
      cancelBtn.type = 'button';
      cancelBtn.className = 'button';
      cancelBtn.textContent = 'Cancel';
      const confirmBtn = document.createElement('button');
      confirmBtn.type = 'button';
      confirmBtn.className = 'button danger';
      confirmBtn.textContent = confirmLabel || 'Confirm';
      actions.append(cancelBtn, confirmBtn);
      dialog.append(p, actions);
      backdrop.appendChild(dialog);
      let settled = false;
      const settle = (value) => {
        if (settled) return;
        settled = true;
        document.removeEventListener('keydown', onKeydown, true);
        backdrop.remove();
        if (previouslyFocused && previouslyFocused !== document.body && typeof previouslyFocused.focus === 'function') previouslyFocused.focus();
        resolve(value);
      };
      const onKeydown = (e) => {
        if (e.key === 'Escape') { e.preventDefault(); settle(false); }
      };
      cancelBtn.addEventListener('click', () => settle(false));
      confirmBtn.addEventListener('click', () => settle(true));
      backdrop.addEventListener('click', (e) => { if (e.target === backdrop) settle(false); });
      document.addEventListener('keydown', onKeydown, true);
      document.body.appendChild(backdrop);
      confirmBtn.focus();
    });
  }

  wireSystemThemeListener();

  window.IIUC = {
    $, $$, esc, api, apiUrl, appUrl, routePath, basePath: BASE_PATH,
    isCrossOriginApi, socketUrl, formObject, setNotice, noticeHtml,
    setLoading, loadConfig, loadSession, renderShell, roleHome, humanTime, relativeTime, navItems, navGroups, logout, connectSocket, state,
    toast, confirmAction, getTheme, applyTheme,
  };
  window.api = api; window.$ = $; window.esc = esc; // compatibility for existing pages
})();

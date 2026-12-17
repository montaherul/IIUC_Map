/*
 * Runtime configuration (loaded before /js/app.js).
 *
 * Same-origin deployments (Express serving public/) can leave this empty: the
 * browser calls the API on its own origin.
 *
 * Split deployments (static pages on Vercel, API on a Node host) set the API
 * origin here or via <meta name="iiuc-api-base" content="https://api.example.com">.
 * `socketUrl` defaults to `apiBaseUrl` when omitted, because Socket.IO shares the
 * API server. Never put secrets in this file - it is public.
 *
 * GitHub Pages: static hosting only (no Node/SQLite/Socket.IO backend). The UI
 * is deployed as a project site; basePath is auto-detected so navigation/assets
 * work under /<repo>/ — including custom domains (e.g.
 * https://montaherulislam.me/IIUC_Map/public/pages/index.html), where the
 * hostname is not github.io but the path contains /public/pages/. apiBaseUrl
 * is then derived as the sibling public/ prefix so the bundled static map
 * JSON (public/api/v1/map/*.json) resolves. Point apiBaseUrl at a running
 * API host (meta iiuc-api-base) for live data instead.
 */
(function () {
  // Clean URLs: GitHub Pages serves page.html at the extensionless /page
  // (and index.html at its directory), but has no redirect rules to hide
  // the .html suffix when the .html URL is opened directly. Strip it from
  // the address bar without reloading (same-origin replaceState only).
  try {
    const p = location.pathname || '';
    if (/\.html$/i.test(p)) {
      const clean = p.replace(/\/index\.html$/i, '/').replace(/\.html$/i, '');
      if (clean !== p) history.replaceState(null, '', clean + location.search + location.hash);
    }
  } catch (_) {}
  if (window.IIUC_RUNTIME_CONFIG) return;
  function meta(name) {
    const el = document.querySelector(`meta[name="${name}"]`);
    return el && el.content ? String(el.content).trim() : '';
  }
  function detectBasePath() {
    const explicit = meta('iiuc-base-path');
    if (explicit) return explicit.replace(/\/$/, '');
    // Project-site snapshot (github.io or a custom domain such as
    // montaherulislam.me): pages live under <prefix>/public/pages/, so the
    // app base is everything up to and including /public/pages. This makes
    // appUrl('/map') -> <prefix>/public/pages/map (extensionless file) and
    // applyBasePath() prefix every root-relative link correctly.
    const path = location.pathname || '';
    const pagesIdx = path.indexOf('/public/pages/');
    if (pagesIdx >= 0) return path.slice(0, pagesIdx + '/public/pages'.length);
    if (location.hostname.endsWith('github.io')) {
      const parts = path.split('/').filter(Boolean);
      return parts.length ? '/' + parts[0] : '';
    }
    return '';
  }
  const basePath = detectBasePath();
  window.IIUC_BASE_PATH = basePath;
  // Bundled static API JSON sits next to pages/ under public/api/..., so the
  // API base is the parent of the pages base (unless explicitly configured).
  const derivedApiBase = !meta('iiuc-api-base') && basePath.endsWith('/public/pages')
    ? basePath.slice(0, -'/pages'.length)
    : '';
  // Submission setup (Team 3): frontend on client port 3003, backend on
  // server port 4003 — preconfigured so a fresh clone just works. When the
  // page itself is served by the backend (port 4003), stay same-origin ('').
  const isLocalHost = ['localhost', '127.0.0.1', '[::1]'].includes(location.hostname);
  const localApiDefault = (!meta('iiuc-api-base') && !derivedApiBase && isLocalHost && location.port !== '4003')
    ? 'http://localhost:4003'
    : '';
  window.IIUC_RUNTIME_CONFIG = {
    apiBaseUrl: meta('iiuc-api-base') || derivedApiBase || localApiDefault,
    socketUrl: meta('iiuc-socket-url'),
    basePath,
  };

  // Rewrite root-relative links/assets for GitHub Pages project sites.
  function applyBasePath() {
    if (!basePath) return;
    const prefix = (url) => {
      if (!url || !url.startsWith('/') || url.startsWith('//')) return url;
      if (url.startsWith(basePath + '/') || url === basePath) return url;
      return basePath + url;
    };
    document.querySelectorAll('a[href^="/"]').forEach((a) => {
      const href = a.getAttribute('href');
      const next = prefix(href);
      if (next !== href) a.setAttribute('href', next);
    });
    document.querySelectorAll('img[src^="/"],script[src^="/"],source[src^="/"]').forEach((el) => {
      const src = el.getAttribute('src');
      const next = prefix(src);
      if (next !== src) el.setAttribute('src', next);
    });
  }
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', applyBasePath);
  else applyBasePath();
})();

// Insecure-origin banner: geolocation (sharing + Directions) is unavailable
// over plain HTTP on non-localhost hosts. Warn once, slim + dismissible.
(function () {
  try {
    if (window.isSecureContext !== false) return;
    var host = String((window.location && window.location.hostname) || '').toLowerCase();
    if (host === 'localhost' || host === '127.0.0.1' || host === '::1' || host === '[::1]') return;
    function showBanner() {
      if (!document.body || document.querySelector('.insecure-banner')) return;
      var style = document.createElement('style');
      style.textContent = '.insecure-banner{position:sticky;top:0;z-index:2000;display:flex;align-items:center;gap:12px;padding:8px 12px;background:var(--surface,#16211C);color:var(--text,#EDE8DF);border-bottom:1px solid var(--border,rgba(237,232,223,.18));font:13px/1.4 system-ui,-apple-system,"Segoe UI",sans-serif}.insecure-banner span{flex:1}.insecure-banner button{flex:none;background:transparent;color:inherit;border:1px solid var(--border,rgba(237,232,223,.35));border-radius:6px;padding:2px 10px;cursor:pointer;font:inherit;line-height:1.4}';
      (document.head || document.body).appendChild(style);
      var banner = document.createElement('div');
      banner.className = 'insecure-banner';
      banner.setAttribute('role', 'note');
      var text = document.createElement('span');
      text.textContent = "You're viewing this site over plain HTTP. Location features (sharing + Directions) only work over HTTPS or localhost \u2014 open the HTTPS link to use them.";
      var closeBtn = document.createElement('button');
      closeBtn.type = 'button';
      closeBtn.textContent = '\u00d7';
      closeBtn.setAttribute('aria-label', 'Dismiss');
      closeBtn.addEventListener('click', function () { banner.remove(); });
      banner.appendChild(text);
      banner.appendChild(closeBtn);
      document.body.insertBefore(banner, document.body.firstChild);
    }
    if (document.body) showBanner();
    else document.addEventListener('DOMContentLoaded', showBanner);
  } catch (_) {}
})();

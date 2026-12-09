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
 * work under /<repo>/. Point apiBaseUrl at a running API host for live data.
 */
(function () {
  if (window.IIUC_RUNTIME_CONFIG) return;
  function meta(name) {
    const el = document.querySelector(`meta[name="${name}"]`);
    return el && el.content ? String(el.content).trim() : '';
  }
  function detectBasePath() {
    const explicit = meta('iiuc-base-path');
    if (explicit) return explicit.replace(/\/$/, '');
    if (location.hostname.endsWith('github.io')) {
      const parts = location.pathname.split('/').filter(Boolean);
      return parts.length ? '/' + parts[0] : '';
    }
    return '';
  }
  const basePath = detectBasePath();
  window.IIUC_BASE_PATH = basePath;
  window.IIUC_RUNTIME_CONFIG = {
    apiBaseUrl: meta('iiuc-api-base'),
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

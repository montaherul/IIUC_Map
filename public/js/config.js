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
 */
(function () {
  if (window.IIUC_RUNTIME_CONFIG) return;
  function meta(name) {
    const el = document.querySelector(`meta[name="${name}"]`);
    return el && el.content ? String(el.content).trim() : '';
  }
  window.IIUC_RUNTIME_CONFIG = {
    apiBaseUrl: meta('iiuc-api-base'),
    socketUrl: meta('iiuc-socket-url'),
  };
})();

# Split Deployment: Static Pages on Vercel + API on a Node Host

The course plan asks for the frontend to be deployable separately. This project
supports that without changing application code:

- **Static site (Vercel):** everything under `public/` (`/css`, `/js`, `/pages`).
- **API/socket/database (Node host):** `src/server.js`, SQLite, Socket.IO, REST.
- **Browser configuration:** `public/js/config.js` + `iiuc-api-base` meta tag.

> Vercel cannot run this Express + Socket.IO + SQLite server as a static site.
> The API host must be a persistent Node environment (VPS, Render, Railway,
> Fly.io, etc.) with a writable disk for SQLite.

## 1. Deploy the API host first

Follow `docs/DEPLOYMENT.md`. Set:

```env
NODE_ENV=production
BASE_URL=https://api.example.com
CORS_ORIGIN=https://iiuc-map.vercel.app
# If you also use a custom domain:
# CORS_ORIGINS=https://iiuc-map.vercel.app,https://map.example.com
COOKIE_SAMESITE=none
COOKIE_SECURE=1
TRUST_PROXY=1
```

Verify:

```bash
curl -fsS https://api.example.com/api/v1/health
```

## 2. Point the static pages at the API

Edit `public/js/config.js` (or inject an override before it):

```js
window.IIUC_RUNTIME_CONFIG = {
  apiBaseUrl: 'https://api.example.com',
  socketUrl: 'https://api.example.com',
};
```

Alternatively set the meta tag in the HTML pages:

```html
<meta name="iiuc-api-base" content="https://api.example.com" />
```

`config.js` reads the meta tag when no global object exists. `socketUrl`
defaults to `apiBaseUrl`, so normally only `apiBaseUrl` is needed. Never put
secrets or private tokens in this file; it is public.

## 3. Deploy the static site to Vercel

`vercel.json` is committed at the repository root:

- `outputDirectory: "public"`
- clean-URL rewrites for `/`, `/login`, `/register`, `/map`, `/dashboard`,
  `/live-location`, `/profile`, `/settings`, `/admin`, `/admin/*`
- `Cache-Control: no-store` for `js/config.js`
- `Referrer-Policy: strict-origin-when-cross-origin`

Steps:

```bash
npm i -g vercel
cd repo
vercel link
vercel --prod
```

If Vercel auto-detects Node because of `package.json`, set the framework preset
to **Other**, leave the build command empty, and set the output directory to
`public`.

## 4. Cross-site cookies and CORS

- The API sends `Access-Control-Allow-Origin` only for origins in
  `CORS_ORIGIN`/`CORS_ORIGINS`, with `Access-Control-Allow-Credentials: true`.
- The browser JavaScript uses `credentials: 'include'` when `apiBaseUrl` is a
  different origin.
- Login cookies are `SameSite=None; Secure` cross-site. This **requires HTTPS**
  on both sites.
- Socket.IO connects directly to the API host with `withCredentials: true`.
- Mixed content is blocked by browsers, so both sites must be HTTPS.

## 5. Verification checklist

- [ ] `https://api.example.com/api/v1/health` returns 200 JSON.
- [ ] Static `/login` page loads assets from the Vercel domain.
- [ ] Network tab shows XHR/fetch calls to `https://api.example.com/api/v1/...`.
- [ ] Login sets a `connect.sid` cookie scoped to the API domain.
- [ ] `/map` loads tiles, campus GeoJSON, and connects Socket.IO.
- [ ] `Origin` is the Vercel domain and the response includes
      `Access-Control-Allow-Credentials: true`.
- [ ] Pending registration → admin approve → login works cross-site.
- [ ] Selected audience and pause/resume behave the same as same-origin.
- [ ] No mixed-content or CORS errors in the console.

## 6. Known split-deployment caveats

- The static site cannot run the admin authorization redirects (they are
  enforced by the API). Admin pages load publicly but immediately check the
  session via `/auth/me` and redirect/deny in JavaScript. The API still
  enforces `requireAuth`/`requireRole` on every request.
- `/socket.io/socket.io.js` is served by the API. The map page loads the client
  dynamically from the configured API/socket origin before connecting.
- Vercel preview URLs change per deployment. Add each preview origin to
  `CORS_ORIGINS` or use a stable production domain.
- SQLite is not shared between Vercel and the API host; all writes go to the
  API host's disk.

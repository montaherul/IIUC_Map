# GitHub Pages (static)

This repo is a Node/Express + SQLite + Socket.IO app, so the full backend cannot run on GitHub Pages.
GitHub Pages hosts the **static UI** from `public/`.

## What works on Pages
- The static pages load (landing/login/map UI layout) under the project base path.
- The 3D explorer can load a bundled campus GeoJSON snapshot (generated during the Pages workflow) via static JSON files under `api/v1/map/`.

## What needs a real backend
- Login/registration, admin, markers, live location, Socket.IO.
- These require the Node server running somewhere (VPS/Render/Railway/Fly.io) with CORS configured.

## Activate
1. Push to `main` (or `montaherul`) or run the workflow manually.
2. In GitHub: **Settings -> Pages -> Build and deployment -> Source: GitHub Actions**.
3. The workflow `.github/workflows/pages.yml` publishes `public/`.

## Connect to an API (optional)
If you deploy the backend, set the API origin in `public/js/config.js`:
```js
window.IIUC_RUNTIME_CONFIG = { apiBaseUrl: 'https://your-api.example.com', socketUrl: 'https://your-api.example.com' };
```
(or add `<meta name="iiuc-api-base" content="...">` to pages). The API must allow the GitHub Pages origin via CORS and use HTTPS cookies (`SameSite=None; Secure`).

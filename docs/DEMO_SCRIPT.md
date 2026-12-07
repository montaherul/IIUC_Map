# Demo Script — IIUC Live Campus Map

Target: ~8–10 minutes. Rehearse on the deployed system when available; the same
script works locally at `http://127.0.0.1:3000`.

## Pre-flight (before the audience arrives)

1. `npm run migrate` and `npm run seed:campus` (idempotent).
2. Confirm `admin@gmail.com` / `123` can sign in (local demo account).
3. Have two non-admin accounts ready: `sharer@iiuc.test` and `viewer@iiuc.test`
   (create via registration + approval during the demo if you prefer to show it).
4. Open three browser windows/profiles:
   - **A** — admin
   - **B** — sharer
   - **C** — viewer (allowed)
   - Optional **D** — outsider (not selected)
5. Confirm the map loads tiles with visible "© OpenStreetMap contributors".
6. Keep `docs/RESOURCE_EVIDENCE.md` and `npm test` output ready as backup proof.

## 1. Public preview (30s)

- Open `/`.
- Show the read-only campus preview and privacy notice.
- Point out: no GPS is exposed publicly; the footer attribution is present.
- Click **Register** to move on.

## 2. Registration → pending (60s)

- On `/register`, create a student account (e.g. `demo.student@iiuc.test`).
- Submit.
- Expected: a success notice says an administrator must approve the account, and
  the form locks. No session is created.
- Try to **Sign in** with that account.
- Expected: refusal "awaiting administrator approval" (`REGISTRATION_PENDING`).

## 3. Admin approval (60s)

- Window **A**: sign in as admin → `/admin/users`.
- Set **Approval = Pending**, find the new account.
- Click **Approve**.
- Expected: badge changes to `approved`, account becomes active.
- (Optional) show **Reject** on a throwaway account and the reason prompt.

## 4. Login and map (60s)

- Window **B**: sign in as the newly approved student.
- Open `/map`.
- Show:
  - 183 campus features (buildings/roads/POIs), layer toggles, legend.
  - Marker create/search if available.
  - OSM attribution and provider selector.

## 5. Selected-audience sharing (90s)

- Window **B**: consent checkbox → Audience = **Selected people only**.
- Pick **viewer** (window C) but not the outsider (window D).
- Expiry = 15 minutes → **Start sharing**.
- Allow the browser location prompt.
- Window **C**: the sharer's live point appears (Socket.IO).
- Window **D**: the sharer's point does **not** appear.
- Say: delivery goes only to the named user's personal room; there is no shared
  "selected" room.

## 6. Pause / resume (60s)

- Window **B**: click **Pause**.
- Expected: the point disappears in B and C; the server keeps the audience.
- Window **B**: click **Resume**; the next GPS update republishes the point.
- Window **C**: the point returns.

## 7. Stop and stale removal (60s)

- Window **B**: click **Stop sharing**.
- Expected: the point disappears everywhere; recipients are cleared.
- Stale demo: start sharing again, then stop sending updates (or deny GPS).
- After ~60s the server sweep emits `location:removed`; the point disappears on
  all clients without a manual refresh. Mention the 60s cutoff and 30s sweep.

## 8. Admin surfaces (60s)

- Window **A**: show
  - `/admin/dashboard` — aggregate stats (users, live points, socket clients).
  - `/admin/locations` — aggregates only, no raw coordinates.
  - `/admin/system-health` — DB/socket/uptime/memory.
  - `/admin/logs` — audit entries for the approve/disable actions.
- Emphasize: admin never sees live coordinates, only aggregates.

## 9. Operations and evidence (45s)

- Show `npm test` → **16/16 passed**.
- Show `npm run check:resources` JSON and `/api/v1/admin/system-health`.
- Mention: `docs/DEPLOYMENT.md` (systemd + Nginx), `docs/SPLIT_DEPLOYMENT.md`
  (Vercel static + Node API), tile policy in `docs/MAP_TILES.md`.

## 10. Close (20s)

- Recap: pending→approval→login, privacy-correct `selected` sharing,
  pause/resume/stop, 60s stale cleanup, audited admin, split-deploy ready.
- Note honestly what is not built: admin map-click picker, boundary editor,
  reports/notices, advanced search (see `docs/KNOWN_LIMITATIONS.md`).

## Failure fallbacks

- **Tiles blocked/offline:** the map shows a local canvas grid; overlays and the
  demo continue. Press **Retry tiles** only if the network recovers.
- **Geolocation denied:** use a second account already sharing, or show the
  pause/resume/stale behavior with the seeded/known good account.
- **Socket disconnected:** reload `/map`; the page re-fetches `/location/visible`
  and reconnects. Check `connect_error` in the console.
- **Database not migrated:** `npm run migrate` then retry; approval columns must
  exist.
- **Cross-site cookie missing in split deployment:** confirm HTTPS,
  `COOKIE_SAMESITE=none`, `COOKIE_SECURE=1`, `TRUST_PROXY=1`, and the exact
  origin in `CORS_ORIGINS`.

## Timing sheet

| Section | Time |
|---|---|
| Public preview | 0:30 |
| Register → pending | 1:00 |
| Admin approval | 1:00 |
| Login + map | 1:00 |
| Selected sharing | 1:30 |
| Pause/resume | 1:00 |
| Stop + stale | 1:00 |
| Admin surfaces | 1:00 |
| Ops/evidence | 0:45 |
| Close | 0:20 |
| **Total** | **~9:00** |

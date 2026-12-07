# Resource & Test Evidence

This file records measured evidence for the course deliverable. The local values
below were captured on the development machine. Replace/augment the deployment
section with results from the live host when it exists.

## 1. Automated tests

Command: `npm test`

Result: **16/16 passed**.

```
ok - health endpoint works
ok - public config exposes compliant tile providers and Referer policy
ok - auth login success and /me
ok - auth invalid credentials rejected
ok - authorization: non-admin cannot access admin stats
ok - admin can access stats and user list
ok - campus/map data: admin creates campus location and authenticated list returns it
ok - markers: authenticated user can create; owner can update
ok - GPS/location: update requires sharing enabled and validates coords
ok - privacy: viewer audience filtering hides non-authorized live locations
ok - socket contract: handlers register expected events (mock)
ok - admin: disabling user removes live location (privacy/safety)
ok - registration: pending until an admin approves, then login succeeds
ok - selected audience: only explicitly named viewers can see the point
ok - pause/resume: point is removed on pause and restored on resume
ok - stale sweep: points older than 60s are removed and reported

16/16 passed
```

Tests use an isolated temporary SQLite database (`tests/run.js`) so they do not
touch `data/app.db`.

## 2. Lint

Command: `npm run lint`

Result: passes (`node --check` on server, config, sockets, locations, auth,
admin, `scripts/check-resources.js`, and `tests/run.js`).

## 3. Resource snapshot — local development

Command: `npm run check:resources`

```json
{
  "checkedAt": "2026-12-07T16:38:40.137Z",
  "node": "v24.19.0",
  "platform": "win32",
  "arch": "x64",
  "pid": 8816,
  "uptimeSeconds": 0,
  "memory": {
    "rssMb": 44,
    "heapUsedMb": 5
  },
  "paths": {
    "database": "D:\\IIUC Map\\repo\\data\\app.db",
    "sessions": "D:\\IIUC Map\\repo\\data\\sessions.db"
  },
  "files": {
    "database": {
      "path": "D:\\IIUC Map\\repo\\data\\app.db",
      "bytes": 81920,
      "modifiedAt": "2026-11-07T19:34:09.536Z"
    },
    "databaseWal": {
      "path": "D:\\IIUC Map\\repo\\data\\app.db-wal",
      "bytes": 1841672,
      "modifiedAt": "2026-12-07T16:37:09.185Z"
    },
    "sessions": {
      "path": "D:\\IIUC Map\\repo\\data\\sessions.db",
      "bytes": 12288,
      "modifiedAt": "2026-11-08T07:40:47.179Z"
    }
  },
  "config": {
    "nodeEnv": "development",
    "registrationEnabled": true,
    "corsOrigins": [
      "http://localhost:3000"
    ],
    "cookieSameSite": "lax",
    "cookieSecure": false,
    "staleSweepMs": 30000,
    "tileProvider": "osm-standard",
    "tileProviderCount": 2
  },
  "counts": {
    "users": 6,
    "pendingUsers": 0,
    "activeUsers": 6,
    "liveLocations": 0,
    "sharingPreferences": 0,
    "campusLocations": 183,
    "markers": 1,
    "auditLogs": 0
  },
  "database": "ok"
}
```

The 44 MB RSS / 5 MB heap figure is the snapshot process, not a sustained load
test. Re-run on the live host under real traffic for the "under 500 MB within
0.5 core" claim.

## 4. Admin system-health (template)

Capture from `GET /api/v1/admin/system-health` as an admin and paste here:

```json
{
  "status": "ok",
  "db": { "status": "ok", "latencyMs": 0 },
  "socket": { "status": "ok", "clients": 0 },
  "uptimeSeconds": 0,
  "version": "0.1.0",
  "lastBackup": null,
  "checkedAt": "YYYY-MM-DDTHH:MM:SS.sssZ",
  "memory": { "rssMb": 0, "heapUsedMb": 0 }
}
```

## 5. Browser evidence (capture on demo/deploy)

| Check | Expected | Evidence |
|---|---|---|
| `/map` campus features | 183 features, overlays render | screenshot + console count |
| Tile requests carry Referer | 18/18 (or all) with Referer | Network tab screenshot |
| Tile provider switch | `osm-standard` ↔ `osm-de`, attribution updates | screenshot |
| Tile failure fallback | canvas grid after 6 errors, overlays intact | screenshot |
| Pending registration | notice says approval required | screenshot |
| Pending login | refused `REGISTRATION_PENDING` | screenshot |
| Admin approve | badge `approved`, login works | screenshot |
| Selected viewer sees point | marker visible | screenshot |
| Outsider sees nothing | no marker | screenshot |
| Pause | marker gone in all windows | screenshot |
| Resume | marker returns after GPS update | screenshot |
| Stop | marker gone, recipients cleared | screenshot |
| Stale (60s) | marker auto-removed without refresh | screenshot + timestamp |
| Split deploy CORS | `Access-Control-Allow-Credentials: true`, exact origin | Network headers screenshot |
| Socket cross-site | `withCredentials`, connected | console screenshot |

## 6. Capacity / uptime template (live host)

| Item | Value | How |
|---|---|---|
| Peak RSS (MB) | `____` | `ps`/`systemd`/APM during demo |
| CPU (cores) | `____` | host metrics during demo |
| Uptime after reboot | `____` | `systemctl status iiuc-map` |
| DB survives reboot | yes/no | row counts before/after |
| Socket clients (peak) | `____` | `/admin/system-health` |
| Last backup | `____` | backup log |

## 7. Notes

- Run `npm run migrate` before `check:resources` on an older database; the
  approval columns must exist.
- `check:resources` is read-only; it does not change data.
- Do not paste real session cookies, passwords, or personal data into this file.

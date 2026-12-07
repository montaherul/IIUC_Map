# Montaherul Islam — Lead + Integration Work Plan

**Prepared for:** Montaherul Islam (Team Lead + Integration, Pair A)
**Based on:** `iiuc-live-campus-map-team-plan.pdf` (22 pages) and a repository audit on 7 Dec 2026
**Repository:** https://github.com/montaherul/IIUC_Map

---

## 0. Your job in one sentence

You own the **contract, the board, the merges, the integration pass, the demo, and the final report** — not everyone else's code.

Your success is not "I wrote the most code." It is:

> Every owner works against one frozen contract, every branch is reviewed and merged by you, `main` always runs, the full flow works for every role on the deployed system, and the demo/report are ready.

---

## 1. Your definition of done

**Status (integration pass):** items marked `[x]` are implemented and verified in
this repository. Items marked `[~]` have committed artifacts/config but need a
real deployment or human action (credentials, live server, PR history, demo
rehearsal) to be fully proven. Items `[ ]` are outside the frozen Montaherul
scope or still open.

You are done when all of these are true:

- [x] A new member can clone `main`, follow the setup guide, and run the app without asking you.
- [x] The API contract, Socket contract, database schema, and GeoJSON format are written down and match the running code (`docs/API.md`, `SOCKET_CONTRACT.md`, `SCHEMA.md`, `GEOJSON.md`).
- [~] Every team member has exactly one named branch; nobody pushes to `main`; only you merge. Local branches exist and rules are documented; remote pushes/PRs need credentials.
- [x] Registration → pending → admin approval → login works (covered by tests).
- [x] Every protected endpoint and socket event rejects the wrong role on the server.
- [x] Sharer, allowed viewer, and outsider behave correctly; outsider receives nothing.
- [x] Pause, resume, stop, expiry, and 60-second stale cleanup remove markers everywhere.
- [~] All 183 campus features load (verified in browser); client-side search/distance/nearby remain open.
- [ ] Student and teacher flows work unaided; no dead buttons.
- [~] Admin can approve a user (done/audited); map-click place add, boundary editor, expiring notice, and report handling remain open.
- [~] Frontend on Vercel calls the backend on the shared server; config is committed, real deploy needs credentials.
- [~] Backend auto-restarts after reboot; database survives; peak memory stays under 500 MB within 0.5 core. systemd/Nginx unit provided; measurement needs the live host.
- [~] Test results and network evidence templates are recorded (`16/16` tests, `docs/RESOURCE_EVIDENCE.md`); final report submission is pending.
- [ ] Demo is rehearsed on the deployed system, not on your laptop.

---

## 2. Current repository baseline (integration pass)

This is what already exists, so you do not re-plan finished work. Rows were
updated after the integration pass.

| Area | Current state | Evidence | Your next action |
|---|---|---|---|
| Active runtime | Express + SQLite + Socket.IO app under `src/`, pages under `public/` | App runs on `http://127.0.0.1:3000` | Freeze this as the only runtime |
| Legacy folders | `backend/` removed; `frontend/` empty | working tree | Keep `src/` + `public/` only |
| SQLite libraries | Runtime uses `sqlite3`; unused `better-sqlite3` removed | `package.json` | none |
| Auth | Login/logout/session/roles work; registration creates a **pending, inactive** user; admin approves/rejects | `src/modules/auth/service.js`, tests | done |
| Realtime | Socket auth, broad audiences, `selected` via `user:<id>` rooms, pause/resume, throttle, stale sweep | `src/sockets/index.js`, `src/modules/locations/*`, tests | done |
| Map | Leaflet map, 183 OSM features, layer toggles, popups, markers, live users, filters, selected audience picker, pause/resume | Browser: 183 features | search/distance/nearby still open |
| Base tiles | 403 fixed; provider registry, selector, offline fallback, manual retry | 18/18 requests carried Referer | tile QA docs in `docs/MAP_TILES.md` |
| Student/teacher pages | Generic dashboard/profile/settings/live-location pages exist; map is the primary experience | `public/pages/*.html` | role-specific polish open |
| Admin | Users/approval wired; campus/markers/categories/locations/logs/settings/system-health pages wired to APIs | `public/pages/admin/*.html`, tests | map picker/boundary/reports/notices open |
| Campus data | 183 OSM features seeded; provenance note exists | `data/iiuc-campus.geojson`, provenance doc | enrichment open |
| Contracts | `API.md`, `SOCKET_CONTRACT.md`, `SCHEMA.md`, `GEOJSON.md`, `DEPLOYMENT.md`, `SPLIT_DEPLOYMENT.md` written and match code | repo docs | keep in sync |
| Tests | 16/16 pass | `npm test` | expand browser/device evidence |
| Deployment | Same-origin default; split config + `vercel.json`, systemd, Nginx provided | `deploy/`, `docs/SPLIT_DEPLOYMENT.md` | real deploy needs credentials |

### The 3 originally failing tests (resolved)

1. `admin can access stats and user list` — fixed by normalizing the admin user-list response shape.
2. `GPS/location: update requires sharing enabled and validates coords` — fixed the `toLower()` validation bug.
3. `socket contract: handlers register expected events` — added `location:pause`.

New coverage added: pending approval, selected-audience privacy/delivery,
pause/resume, stale sweep, admin-disable removal.

---

## 3. Priority gaps

### P0 — must be closed before integration can be called "done"

1. **[x] Freeze the contract.** One document set, matching code: schema, REST, Socket, GeoJSON.
2. **[x] Registration approval.** Pending users cannot log in; admin approves/rejects; audit entry.
3. **[x] Privacy-critical realtime.** `selected` audience, pause/resume, throttle, expiry, 60-second stale cleanup, reconnect snapshot.
4. **[x] Fix the 3 failing tests** and add tests for approval and pause/resume (now 16/16).
5. **[x] Split deployment config.** One shared backend base address for API and Socket.IO; no hardcoded localhost or relative API paths in Vercel-served pages.
6. **[x] Repo hygiene.** Remove legacy `backend/`; remove unused `better-sqlite3`; confirm one runtime.
7. **[ ] Admin map picker + boundary editor.** Still open (admin CRUD exists; map-click picker/boundary editor not built).
8. **[~] Branch/merge discipline.** Local branches + rules exist; remote PR history needs credentials.

### P1 — required for a credible final demo

- Client-side search index, result fly-to, detail card.
- Marker clustering at low zoom.
- Distance/direction/walking time and nearby list.
- Mobile bottom sheet.
- Student/teacher role-specific dashboards.
- Audience picker including selected named users.
- Favourites, recents, English/Bengali toggle.
- Admin approval, reports, notices, moderation, activity log.
- Deep's verified/enriched data and QR links.
- Vercel + shared-server deployment, systemd, Nginx, resource test.
- Tile QA evidence and updated docs.

### P2 — polish after the demo path is safe

- Accessibility pass.
- Loading/empty/error states everywhere.
- Documentation polish.
- Performance tuning under the 0.5-core limit.

---

## 4. Three-week plan (adjust to your real deadline)

### Week 1 — Freeze and unblock

| Day | Focus | Concrete output |
|---|---|---|
| Day 1 | Audit + board | Board live; every task has one owner, pair, dependency, DoD; branch rules posted |
| Day 1 | Repo hygiene | Legacy `backend/` removal approved and merged; unused SQLite package assigned |
| Day 2 | Contract freeze | Schema, REST, Socket, GeoJSON docs updated; every endpoint/event checked against code; published to all pairs |
| Day 3 | P0 fixes start | Rakib: pending approval + auth tests; Ibrahim: pause/resume + selected audience; Sajid: approval UI |
| Day 4 | First review window | Review and merge first vertical slices; run `main` after each merge |
| Day 5 | Integration smoke | Full local flow as visitor/student/teacher/admin; list mismatches; update contract same day |

**Week 1 exit condition:** contract frozen, approval flow working, pause/resume present, 3 failing tests fixed or assigned with failing tests committed.

### Week 2 — Build and merge continuously

| Day | Focus | Concrete output |
|---|---|---|
| Day 6 | Map + pages | Jamiul: search/clustering/distance; Arfin: dashboards/audience picker |
| Day 7 | Admin + data | Sajid: map picker/boundary/reports/notices; Deep: verified enrichment |
| Day 8 | Merge window | Merge completed slices; re-run all affected role flows |
| Day 9 | Split deployment | Romen: Vercel frontend config + backend base URL; you verify CORS/cookies/socket |
| Day 10 | Privacy tests | Sharer/viewer/outsider; pause/resume/stop/expiry/stale; record evidence |

**Week 2 exit condition:** every P0 closed; P1 mostly merged; deployed frontend talks to deployed backend.

### Week 3 — Prove and present

| Day | Focus | Concrete output |
|---|---|---|
| Day 11 | Full test pass | Authentication, authorization, privacy, GPS lifecycle, multi-client, split deployment |
| Day 12 | Resource + failure tests | Peak memory/CPU recorded; reboot persistence; tile fallback; offline/error states |
| Day 13 | Fix window | Only test failures and integration bugs; no new features |
| Day 14 | Demo rehearsal | Full demo on deployed system; time it; fix gaps |
| Day 15 | Submission | Final report, setup guide, test evidence, handover checklist |

> If your actual deadline is shorter, compress Week 1 to 2 days and cut P2 entirely. Tell me the deadline and I will convert this into exact dates.

---

## 5. Your daily operating rhythm

Keep this routine even when the team is busy:

- **09:30 — 15-minute stand-up.** Each person: finished, next, blocker. You record decisions and contract changes.
- **10:00 — PR review window.** Read the diff against the contract; run the slice; test affected roles.
- **13:00 — Merge window.** Merge only reviewed, working slices. Immediately pull `main` and smoke-test.
- **16:30 — Board + contract update.** Update task states, blockers, and any contract change in the same document/PR.
- **Friday — Integration demo.** Run the end-to-end flow as student, teacher, and admin; record evidence.

Rules you enforce:

1. No one pushes directly to `main`.
2. No one merges their own branch.
3. No feature starts without a contract shape.
4. No fake data, fake GPS, or dead buttons.
5. A task is done only when it works end to end for every affected role and its test passes.
6. Contract changes are announced the same day and updated in the same PR.

---

## 6. Branch and merge protocol

Branch names from the PDF:

`montaherul`, `rakib`, `ibrahim`, `jamiul`, `arfin`, `sajid`, `deep`, `romen`

Your merge loop:

1. Member pushes finished work to their own branch and opens a PR.
2. You read the diff against the frozen contract.
3. You run the app and test the vertical slice as every affected role.
4. You comment with file, line, what must change, and why.
5. Member fixes on the same branch; you re-review the fix.
6. You merge only when the slice works end to end.
7. You pull `main`, re-run the smoke flow, and announce any contract change.
8. If a branch is not ready, send it back. Do not fix another owner's module yourself unless it is a one-line integration blocker you document.

### PR review checklist

- [ ] Scope matches the contract and the owner's section.
- [ ] No direct `main` push, no unrelated files.
- [ ] Server-side permission check for every protected action.
- [ ] Real API/socket call, not placeholder data.
- [ ] Database change is in schema/migration, not hand-edited.
- [ ] Audit entry for every admin action.
- [ ] Tests added or updated; `npm test` and `npm run lint` pass.
- [ ] No secrets, no `.env`, no database file committed.
- [ ] UI has loading, empty, error, and refusal states.
- [ ] Docs updated if behavior or contract changed.

### Merge order that reduces conflicts

1. Foundation/contract changes (Rakib).
2. Realtime/socket changes (Ibrahim).
3. Map/data shape changes (Jamiul + Deep) after the format is frozen.
4. Pages/admin UI (Arfin + Sajid) after APIs are stable.
5. Deployment/docs (Romen) last, from merged `main`.

---

## 7. Handoffs you must actively manage

You receive work from all seven members. Do not wait for them to volunteer status.

| Owner | You need from them | When | Your check |
|---|---|---|---|
| Rakib | Schema, API contract, auth/approval, role tests, health, backup | Week 1 | Server rejects wrong roles; pending user blocked |
| Ibrahim | Socket contract, audience rooms, pause/resume, expiry, privacy evidence | Week 1-2 | Outsider receives nothing; markers removed everywhere |
| Jamiul | Map page, layers, search, distance, mobile, tile fallback | Week 2 | 183 features; search local; phone usable |
| Arfin | Student/teacher pages, audience picker, favourites, recents, i18n | Week 2 | No dead buttons; full walk unaided |
| Sajid | Approval UI, map picker, boundary editor, reports, notices, logs | Week 2 | Every action audited; no live coordinates in admin |
| Deep | Verified data, enrichment, provenance, QR links | Throughout | Every feature has a source; file matches map |
| Romen | Vercel + backend deployment, test evidence, setup guide | Week 3 | Deployed flow works; resource limits recorded |

Your handoff to everyone:

- Frozen skeleton and contracts.
- Board with every task owned.
- Review decisions and contract changes.
- Merged `main` for Romen.
- Final demo and report.

---

## 8. Risk register

| Risk | Why it matters | Mitigation |
|---|---|---|
| Contract drift | Four pairs build four systems | Freeze early; update contract in the same PR as the change |
| Approval flow ignored | Anyone can register and use the app | Make pending status a P0; test pending login refusal |
| Selected audience leak | Privacy promise broken | Server-side recipient list, no broadcast-then-filter; outsider test |
| Split deployment breaks cookies/CORS | Vercel frontend cannot log in or open sockets | Test from Vercel origin early; `SameSite=None; Secure`; CORS allowlist |
| Lead becomes bottleneck | PRs sit for days | Fixed review windows; send back incomplete PRs with specific comments |
| Lead does everyone's work | Owners disengage; merge conflicts | Enforce one owner per module; only fix documented integration blockers |
| Tests left until the end | 3 failures become 20 | Fix current 3 this week; require tests in every PR |
| Tile provider block returns | Map looks broken during demo | Keep provider config + fallback; use `osm-de` or a dedicated provider in production |
| Fake data slips in | Academic integrity and trust | Deep verifies and records sources; you reject invented fields |
| Deployment left to last | Demo fails on the server | Romen prepares Vercel/systemd/Nginx from Week 1, not Week 3 |

---

## 9. Your immediate next 10 actions

Do these before writing more code:

1. **Create the shared task board** with columns: Backlog, In Progress, In Review, Blocked, Done. Add owner, pair, dependency, DoD.
2. **Post the branch rule** in the team channel: named branch per person, PR to `main`, only Montaherul merges.
3. **Create or verify all eight branches** in the repo.
4. **Diff the contract docs against the code** and list every mismatch. Cap the first pass at the 10 most important.
5. **Assign the P0 gaps in writing** (approval, selected audience, pause/resume, split deployment, repo hygiene, 3 test failures).
6. **Confirm `backend/` is unused**, then remove or archive it in your `montaherul` branch.
7. **Ask Rakib** to remove `better-sqlite3` and implement pending registration + approval tests.
8. **Ask Ibrahim** to add `location:pause`/`resume`, `selected` audience, throttle, and stale cleanup with outsider tests.
9. **Ask Romen** for a one-page split-deployment plan and test matrix, due this week.
10. **Schedule the first end-to-end demo** for the end of Week 1, even if some features are still stubs. It exposes integration gaps early.

---

## 10. Personal checklists

### Contract freeze checklist

- [ ] Database schema: every table, field, type, relationship, index.
- [ ] REST: method, path, auth role, request shape, response shape, error codes.
- [ ] Socket: event name, direction, payload, audience, lifecycle, ack/error shape.
- [ ] GeoJSON: property names, categories, detail-card fields, coordinate rules.
- [ ] One shared backend base address for split deployment.
- [ ] Contract published where every member can read it.
- [ ] Contract change process agreed: lead approval + same-day update.

### Before you merge

- [ ] PR is from the owner's named branch.
- [ ] Diff matches the contract.
- [ ] You ran the app; the slice works for the affected roles.
- [ ] `npm run lint` passes.
- [ ] `npm test` passes, or the only failures are documented and owned.
- [ ] No secrets, no database files, no unrelated changes.
- [ ] Docs updated if behavior changed.

### After you merge

- [ ] Pull `main`.
- [ ] Run the main flow: register/login, map, share, stop, admin action.
- [ ] Check the board and contract are current.
- [ ] Announce the merge and any contract change.

### Final handover (from the PDF)

- [ ] Contract frozen and matches what was built.
- [ ] All PRs reviewed and merged.
- [ ] Pending user blocked; approved user active.
- [ ] Every role tested against every protected API.
- [ ] Two users see each other live; outsider gets nothing.
- [ ] Pause, stop, expiry, 60-second stale cleanup remove markers everywhere.
- [ ] All 183 features load; search, distance, nearby work.
- [ ] Student and teacher complete the flow unaided.
- [ ] Admin approves, adds a place by click, posts an expiring pin, handles a report.
- [ ] Admin dashboard shows aggregates only, no live coordinates.
- [ ] Data verified; provenance accurate; no invented entries.
- [ ] Frontend live on Vercel; login/API/socket verified from Vercel.
- [ ] Backend live, auto-restarts, database backed up.
- [ ] Resource test recorded: under 500 MB within 0.5 core.
- [ ] Tests and network evidence recorded.
- [ ] Setup guide and docs complete; demo rehearsed on deployed system.
- [ ] Name spellings confirmed for final submission.

---

## 11. What you personally should not do

- Do not rewrite another owner's module silently.
- Do not merge unreviewed or half-wired work.
- Do not change the contract without telling every pair the same day.
- Do not add features outside the contract on impulse.
- Do not let the team start building on imagined API shapes.
- Do not become the bottleneck by sitting on PRs.
- Do not present fake data, fake GPS, or a dead button as progress.
- Do not test only on your laptop and discover the server problems at the demo.

---

## 12. First-week scorecard

At the end of Week 1, you should be able to answer "yes" to all of these:

- [ ] Does every member know their branch, owner area, and next task?
- [ ] Is the contract frozen and published?
- [ ] Can a pending user be blocked and an approved user log in?
- [ ] Does `npm test` pass, or does every failure have a named owner and a failing test?
- [ ] Is `main` runnable after every merge?
- [ ] Is the legacy `backend/` gone or clearly archived?
- [ ] Is there one SQLite library?
- [ ] Is the first end-to-end demo scheduled?
- [ ] Is Romen's deployment plan started?
- [ ] Is the board current?

If any answer is "no," that is your next action — not a new feature.

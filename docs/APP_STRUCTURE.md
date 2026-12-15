# IIUC Live Campus Map — App Structure Audit

Audit date: 2026-12-15 · Scope: current working tree in `repo/` (not GitHub `main`).
Method: read every page under `public/pages/**`, `public/js/app.js` (`renderShell`/`navItems`/`navGroups`/badges),
`public/js/config.js`, `src/server.js`, `rust-backend/src/routes/pages.rs`, `vercel.json`;
counted `data/iiuc-campus.geojson` and read `data/app.db` with temp scripts in
`C:\Users\Montaherul\AppData\Local\Temp\opencode` (`audit.js`, `audit2.js`, `dbcheck.py`).
Baseline from lead (not re-run here, no servers started): `npm test` 17/17 · Team 3 ports
client 3003 / server 4003 preconfigured (`public/js/config.js:62-68`) · single merged `app.css` theme ·
`renderShell` public/app variants exist · map workspace and real profile/settings/live-location pages exist ·
admin pages sit on shell with toasts/confirms. **Gap: screenshots deferred — no browser automation in this env;**
all findings below are from static code/data inspection only.

Routes are defined identically in three places: `vercel.json:7-27` rewrites,
`src/server.js:142-160`, `rust-backend/src/routes/pages.rs:30-44` (admin guard: `pages.rs:49-55`).

---

## 1. Sitemap per role — current vs target

### Current

| Role | Sees (routes) | Nav actually shown |
|---|---|---|
| Visitor (signed out) | `/` `/map` `/map3d` (+`/explore` alias) `/login` `/register` | Top nav: Home, Map, 3D Map, Login, Register (`app.js:114-122`, if registration enabled). `/map3d` keeps static links Home/Map/3D Map/Login even signed in. |
| Student | above + `/dashboard` `/live-location` `/profile` `/settings` | Sidebar groups Main[Dashboard, Map, 3D Map, Live Location] Account[Profile, Settings] (`app.js:167-178`); bottom mobile nav: Dashboard, Map, 3D Map, Live Location, Profile (`app.js:319-325`). Map page adds own panel nav. |
| Teacher | **Identical to student.** No teacher-only page, nav item, or capability found in `navGroups`/routes. Role string differs only (`teacher` passes the `teachers` socket room, `src/sockets/index.js:69`). | Same as student. |
| Admin | above + 9 admin pages | Sidebar Main[Map, 3D Map, Live Location] Admin[Dashboard, Users, Campus, Markers, Categories, Locations, Logs, Settings, System health] Account[Profile, Settings] (`app.js:143-166`). `/dashboard` redirects admin → `/admin/dashboard` (`dashboard.html:123`). |

### Target (proposed, needs approval §5)

| Role | Routes |
|---|---|
| Public | Home `/`, Map `/map`, 3D Map `/map3d`, Login `/login`, Request account `/register` (label only) |
| Student/Teacher app (one role in UI until a real teacher capability exists) | Map, 3D Map, Live Location, Profile (sharing prefs merged here; absorbs `/settings`, replaces `/dashboard`) |
| Admin area (separate shell) | Dashboard, Approvals (inside Users), Places (today's Campus), Markers (decision §5), Users, Categories, Locations, Logs, App settings, System health |

Current-state gaps vs target: student `/dashboard` and `/settings` are extra (dashboard duplicates
map + sharing; settings duplicates profile account rows + sharing controls already on Live Location/map).
Admin nav label "Campus" ≠ target "Places"; admin "Settings" ≠ "App settings"; public nav "Register" ≠
"Request account" (register page H2 already says "Request account", title/nav/CTA still say Register).

---

## 2. Per-screen inventory

Legend: **R1** = header badges `Online / Session / Socket: idle|connecting|connected|not started`
(`app.js:221-239,287`, also hard-coded in many page headers). **R2** = "Sharing is opt-in, audience-restricted,
and ends on stop, expiry, or stale timeout…" (Home cards, Live Location, Map panel). **R3** = "Account details
are managed by an administrator." (Profile, Settings). **R4** = 5-option Audience select duplicated on
Live Location, Settings, Map (Dashboard has a shorter 4-option variant, no "Selected people").
**R5** = admin sidebar copy repeated statically in every `admin/*.html` then overwritten by `navGroups`.
**R6** = footer "© app · Base map © OpenStreetMap contributors" (auto-added by `renderShell`, `app.js:348-353`).

| Page / route | Who · one job | Nav shown | Counts / debug present | Repeated copy | Raw values shown |
|---|---|---|---|---|---|
| Home `/` | Public · explain + preview | R1 + top nav | `previewStatus/List`, badge-session/socket | R1 R2 R6; hero "role-aware access", "deployment hardening" | category names in preview list |
| Login `/login` | Public · sign in | top nav, R1 | `sessionInfo` "Checking session…" | R1; "role-aware campus features"; footer "session and CSRF controls" | — |
| Register `/register` | Public · request account | top nav, R1 | — | R1; "terms presented by this deployment"; "conditional on server configuration" | role values student/teacher |
| Map `/map` | Public+user · browse/search/add/share | own sidebar+panel, Logout | `countBuildings/Roads/Pois (0)`, `campusCount`, `markerCount`, `locStateBadge`, `tileStatus`, legend counts | R2 R4 R6; long legal note (provider/ODbL/HTTPS) | lat/lng fields (5dp), per-item `Source: OpenStreetMap way/…`, `recordedAt/expiresAt` ISO, live popup times |
| 3D Map `/map3d` (+`/explore`) | Public+user · 3D browse/directory | static Home/Map/3D/Login + R1 | `resultCount` "0 places", `dataBadge` LOADING, `statusDot/Text`, `countHint` | R1 R6; "OSM snapshot" ×3, "heights estimated (9 m)" | coords, `detailSource` "OSM snapshot", per-item source link |
| Dashboard `/dashboard` | Student/teacher · welcome+mini-map+share | own static sidebar (Dashboard, Full Map…) + bottom nav; duplicates shell | roleCard, `poiCard`=GeoJSON count (183), `liveCard`, share/net badges | R4(short) "Admin controls are hidden", "Loaded from campus GeoJSON" | raw role string, feature count |
| Live Location `/live-location` | Signed-in · consent+start/stop sharing, who-sees-me | sidebar, R1 | `llStateBadge`, `llStatusText`, `llGeo` "GPS idle." | R1 R2 R4 R6 | GPS lat,lng+accuracy live text, `expires_at` ISO in status lines |
| Profile `/profile` | Signed-in · show my account | sidebar, R1 | approval/active "Member since" rows (raw ISO if present) | R1 R3 R6; Quick links incl. Settings | email, raw role, raw `approval_status`, `created_at` |
| Settings `/settings` | Signed-in · sharing prefs (duplicates Profile+Live Location) | sidebar, R1 | `stShareBadge/Text`, account rows | R1 R3 R4 R6; long "Saving preferences sends…" note | `expires_at` ISO ("until …"/"would expire …") |
| Admin Dashboard `/admin/dashboard` | Admin · totals at a glance | R5 | 10 stat cards incl. "Socket clients", usersByRole badges, recent audit list | R5; "user(s) awaiting approval" banner | audit `created_at` ISO, `target_type #id`, actor email |
| Admin Users `/admin/users` | Admin · create/approve/role/disable | R5 | approval filter; per-row Approve/Reject | R5 | email, lowercase role, `created_at` ISO, approval raw value |
| Admin Campus→Places `/admin/campus` | Admin · CRUD campus places | R5 | verified badge; filters | R5 | lat,lng, per-row `source` (OSM way/…), description, "by {name} · {updated_at ISO}" |
| Admin Markers `/admin/markers` | Admin · moderate user markers | R5 | "Showing X–Y of Z" paging | R5 | coords, `created_at` ISO, owner name |
| Admin Categories `/admin/categories` | Admin · CRUD categories | R5 | kind badge, colour swatch | R5 | "sort {n} · id {n}" per row, raw `campus\|marker` kind |
| Admin Locations `/admin/locations` | Admin · aggregate sharing + audited lookup | R5 | stat cards: Total/Active/Sharing/Not sharing/Live/Stale/Expired points; byAudience/byRole lists | R5; "written to the audit log as location.admin_lookup" | audience raw values (`all_authenticated`…), lookup coords + `recorded_at/expires_at` ISO |
| Admin Logs `/admin/logs` | Admin · audit search | R5 | filters (actor id, action) | R5; "Passwords, cookies, tokens and raw GPS are never logged" | `created_at` ISO, action codes, `target #id`, details JSON (220 ch) |
| Admin Settings→App settings `/admin/settings` | Admin · edit settings keys | R5 | one text input per key, raw key names | R5 | all 15 keys/values verbatim (see §5) |
| Admin System health `/admin/system-health` | Admin · service status | R5 | health cards + Refresh | R5 | "`Raw: {JSON}`" line, `checkedAt` ISO, ms/uptime/version |

Shell notes: `renderShell` (app.js:246-359) injects R1 only when `#badge-session` absent, adds bottom nav +
footer, and for app shell replaces top nav with a `Name (role)` chip. Pages disagree: Dashboard/Map own their
navs (left untouched by design, app.js:277-279), 3D map's static nav never updates for signed-in users.

---

## 3. Copy rules

Ban in all user-visible text (code comments/logs exempt). Found instances cited.

| Banned jargon | Say instead | Found in |
|---|---|---|
| Socket: idle/connecting/connected/not started; "Socket clients" | (nothing — remove badge; if needed: "Live updates on/off") | `app.js:234-237,287`, most headers, admin dashboard/health |
| Session chip / "Checking session…" / "your signed-in session" | "Signed in as …" / "Not signed in" | headers, `profile.html:32`, login |
| CSRF | (nothing) | login footer |
| snapshot / "OSM snapshot" | "OpenStreetMap data" | `map3d.html:116,120,296,299` |
| deployment / "server policy/configuration" / "deployment hardening" | "IIUC policy" / plain condition ("accounts need approval") | home, register |
| role-aware | (nothing, or "for students and teachers") | home hero, login |
| stale (timeout/points) | "too old to show" / "last update too long ago" | Live Location, Map, admin Locations |
| GPS idle / raw GPS readout | "Location is off" / "Sharing your location now" (no coords readout) | `live-location.html:73,159`, map `#geo` |
| raw ISO timestamps (`2026-…Z`) | "today 3:05 PM", "2 min ago", or omit | logs, users, markers, campus rows, profile, locations lookup |
| per-row source lines ("Source: OpenStreetMap way/…", "by … · updated_at") | one credit line: "Map data © OpenStreetMap contributors (ODbL)" in footer/map corner | map popups, `map3d` detail, admin Campus |
| database counts as page content / raw ids (`sort 1 · id 93`, `#42`, opacity counts) | human counts only where they help ("3 waiting for approval" is OK; GeoJSON count/"0 places" loading states are not content) | dashboard `poiCard`, categories rows, logs/dashboard audit |
| raw enum values (`all_authenticated`, `student`, `pending`) | "Everyone signed in", "Student", "Waiting for approval" | audience selects, admin tables |

Privacy stated **once, at the decision point**: one short block beside the consent checkbox on
Live Location ("Only the people you pick can see your dot. It disappears when you stop or the time
runs out.") plus one line on Request account. Delete the repeated variants (Home Privacy card + footer
notice, Map legal paragraph beyond the OSM credit, Login/Home "no background GPS" repeats).

---

## 4. Data curation plan (data-audit numbers)

Source: `data/iiuc-campus.geojson` (temp node scripts, 2026-12-15). Properties on all 183 features:
`osmType, osmId, name, kind, category, source, description`. `source` is unique per feature
("OpenStreetMap way/{id}" ×176, "node/{id}" ×7) — never show it per row (§3).

| Measure | Value |
|---|---|
| Total features | **183** (Polygon 138, LineString 38, Point 7) |
| Categories (`category`=`kind`) | Buildings/building **123**, Roads & Paths/road **38**, Campus Facilities/poi **22** |
| Named (name non-empty, not "Unnamed…") | **48** features / 47 distinct names (building 27, road 4, poi 17) |
| Unnamed (empty name in GeoJSON) | **135** (building 96, road 34, poi 5); DB seed rewrites these to "Unnamed building/road/campus facility (OSM way/…)" in `campus_locations` (183 rows, ids 917–1099) |
| Duplicate names (normalized lower/trim/collapse) | **1 pair**: "Female Academic Zone, IIUC" ×2 (~64 m apart) |
| DB-only categories (`src/db/migrate.js:67`) | Academic, Administrative, Facility (campus) + General (marker) — coexists with imported Buildings/Roads & Paths/Campus Facilities (ids 93–95): 7 total |

**Rule: geometry ≠ directory.** Draw all 183 footprints on both maps (unnamed included, unlabelled).
Directory/search (3D rail, map search, home preview) shows **curated named places only** — the 48 named
features minus approved removals (§5) plus admin-added verified places. Unnamed excluded from directory
and from `searchFeatures` "Unnamed …" fallbacks (`src/modules/map/service.js:138`).

**Dedupe rule:** flag when normalized name matches (strip trailing ", IIUC" and punctuation) **and**
centres are within ~200 m or bboxes overlap. Candidates: "Female Academic Zone, IIUC" ×2, plus the third
nearby "Female Academic Zone" (poi) — human decides: one directory entry, all geometries kept.

**Student taxonomy (max 8, derived from the 47 real names):**
1 Academic buildings — Academic Building 2 / 5 / -4, CSE Dpt/Extension ×2, Faculty of Science & Eng., Business Admin, SHIS, Law
2 Admin & services — Administrative Building 1, Post Office, Service Center, Substation, Water Treatment Plant
3 Library & study — Central Library, DBA Seminar Library
4 Food & shops — Cafeteria, Departmental Store
5 Worship & landmarks — Central Mosque, Shaheeed Minar, Central Auditorium
6 Sports & outdoors — Central Field, Sports Center, Basketball/Volleyball ground, iiuc pond, Flower Nursery
7 Halls & residence — Hazrat Uthman (R) Hall, Teachers/Staffs Dormitory, Male/Female Academic Zone
8 Roads & getting around — IIUC Road, FSE Road, Engineer Bridge, VIP Car Parking, Hostel Rd

Maps from GeoJSON kinds: Buildings(27 named)→1,2,4,5,7 mostly; Campus Facilities(17)→3,5,6,8;
Roads & Paths(4)→8. DB seed categories Academic/Administrative/Facility should retire or alias into this.

**Typo candidates (fix after approval, not decided here):** "IIUC CSE **Extention** Building 2"→Extension;
"IIUC **Shaheeed** Minar"→Shaheed?; "IIUC **Staffs** Dormitory"→Staff?; "Faculty **Of** Law" casing;
"**iiuc** pond" casing; "IIUC Faculty of Business Administration, **IIUC**" duplicated suffix;
"CSE **Dpt**" abbreviation.

**Junk/suspicious candidates for human approval (flagged only, incl. pattern matches):**
single-token names "Meow", "Istishon"; "Department of ALL"; "Allahr Dan Hotel" (hotel, off-campus node);
"International Islamic University Chittagong" (whole-campus polygon, not a destination);
"IIUC Engineer Bridge" (unclear name); "Hotashar Chottor" (transliteration check). No lowercase-single-word,
≤3-char, or numeric-only names exist. Hotel/Hostel-word matches: "Allahr Dan Hotel",
"Academic Building 5 - Hostel Rd" (road, likely legitimate — included for completeness).

**Seed/test accounts to purge — list only (from live `data/app.db`, 19 users; none edited):**
`admin@iiuc.local` "Administrator" (bootstrap default, `.env.example:42` — keep-or-replace decision),
`t1@iiuc.local`/`t2@iiuc.local` ("User One/Two"), demo trio `admin@gmail.com`/`teacher@gmail.com`/
`student@gmail.com` ("…Demo"), six `dashboard-test-*@example.test` ("Dashboard Test", ids 8–13),
`outside-test-*@example.test`, `muse.student@iiuc.test`, `muse.teacher@iiuc.test`;
`rakibiiuc233213@gmail.com` (pending, inactive — review, don't auto-purge);
three `@ugrad.iiuc.ac.bd` students (presumed real — confirm). Ephemeral test seeds in `tests/run.js`
(`*@iiuc.test`: admin/teacher/student/sharer/selector/allowed/other/pauser/stale/disable/pending) are
test-DB only, listed for completeness. Markers table holds 3 rows (ids 1–3).

---

## 5. Decisions needing approval

1. **Default sharing audience.** Backend fallback today is `all_authenticated` (`locations/service.js:121`);
   every UI preselects it. "Students & teachers" (backend `students`) is the broadest signed-in campus
   audience (includes teachers+admins per socket rooms). **Recommendation: default = Selected people** —
   live GPS is the sensitive feature; nobody is auto-broadened, and choosing nobody blocks sharing with a
   prompt instead of silently widening. Cost: one extra tap; no recipients yet ⇒ "No one else has joined —
   pick a student/teacher audience instead" escape hatch. Alternative if team wants one-tap demo: default `students`.
2. **Audience labels ≤4 human choices** → backend mapping (keep 5 backend values for compatibility, offer 3):
   "Selected people"→`selected`; "Students & teachers"→`students`; "Teachers only"→`teachers`.
   Drop `all_authenticated` and `campus` from UI: they are indistinguishable to users (same rooms,
   `src/sockets/index.js:19,65-66`) and `students` already covers the whole campus community.
3. **Label renames:** Register→**Request account** (nav/title/CTA; H2 already changed);
   admin Settings→**App settings**; student Settings **merged into Profile** (retire `/settings`, redirect→`/profile`;
   sharing controls live on Profile + Live Location only).
4. **Markers vs Places:** Markers today = separate table + admin page + Map "Add marker" form + layer toggle.
   Recommendation: **one Places concept in UI** ("Places" list; user-added shown with "Added by a student"
   badge), backend table can stay initially. Needs explicit approval — affects 3 navs + 1 form.
5. **15 admin settings keys** (`src/modules/settings/service.js:4-20`, rendered raw today):
   keep as human "App settings" (grouped): `map.center_lat/lng`, `map.zoom`, `map.max_zoom`,
   `map.bounds_*` (4), `map.bounds_strict` → "Campus map view & area".
   Hide as developer config (env/code, remove from App settings UI): `map.tile_url`, `map.tile_attribution`,
   `routing.enabled`, `routing.provider`, `search.debounce_ms`, `search.max_results`.
   `routing.enabled` is a feature flag — decide with (4).

---

## 6. Phase plan 1–8 (summary + current gaps)

| # | Phase | Gap today |
|---|---|---|
| 1 | This inventory + copy freeze (§2–3 ban list adopted) | Jargon in §2/§3 present on 15+ screens |
| 2 | Shell/nav cleanup: remove R1 badges, unify `navItems`/`navGroups`, fix 3D static nav | Badges, duplicate own-navs (Dashboard/Map), stale 3D nav |
| 3 | Public pages copy: Home/Login/Request account, privacy once (§3) | Repeated privacy blocks, "Register"/"deployment" copy |
| 4 | Student app consolidation: retire `/dashboard`+`/settings`, sharing into Profile/Live Location | 3 places control sharing with different audience lists |
| 5 | Data curation: 183 draw / curated directory, dedupe+typos+junk (§4 approvals) | Unnamed styled as names; junk names searchable |
| 6 | Admin cleanup: Places rename, App settings grouping (§5.5), humanize tables/logs timestamps | Raw keys/ISO/ids/source lines everywhere |
| 7 | Sharing defaults: Selected-people default + 3-label audiences (§5.1–2) | Default `all_authenticated`, 4–5 confusing labels |
| 8 | QA: tests, then screenshots | **Screenshots deferred (no browser automation here)**; this audit is static-only; `npm test` 17/17 per lead baseline |

---

## v3 addendum (2026-12-15)

This addendum is the v3 frozen spec and supersedes the v2 body (§1–§6) where they conflict;
§1–§6 remain the historical audit record. The v2 doc had no separate §8 status section, so the
v2-completed list below consolidates its §6 phase plan with the shipped facts carried into v3.

### 1. What v2 already completed vs what v3 still adds

**Done in v2 (do not rebuild):**

- Shell menus: unified `renderShell`/`navGroups` shell for public, app, and admin variants.
- Map-first workspace: the map is the app home base for signed-in users, not the old dashboard.
- Sharing flow: consent, start/stop, and who-sees-me on Live Location/Profile; audiences
  simplified to three labels (see §3 below) with Selected people as the default.
- Settings merged into Profile: user `/settings` retired into Profile; admin settings page
  labelled "App settings" in v2 (renamed again in v3, see below).
- Admin list-first rebuild: admin pages rebuilt list-first on the shell (no raw dumps first).
- Directory seeded at **39 curated places** (taxonomy in §3); test-account purge list (§4)
  and banned-jargon list (§3) recorded and adopted as copy/data rules.
- Teacher presented as the same user UI as students (no teacher-only surface; see §3).
- Demo doc written and v2 archive retained, so v3 work is additive on a documented baseline.

**What v3 still adds (this pass, unless marked gap in §4):**

- Light/Dark/System themes per the frozen spec in §2, including a theme choice on Profile.
- Remaining declutter: map layer counts and any residual debug/raw-count readouts on the map.
- Map experience: category chips, directions, nearby places, and favourites.
- Admin Places: bulk curation of the curated directory plus a map picker for coordinates.
- Admin settings rename: "App settings" → **Site settings** (supersedes the v2 label).
- Profile theme choice: Light / Dark / System control persisted per §2 (device-local pref).

### 2. Frozen theme spec (for the CSS agent)

Canonical tokens (15) plus the existing `public/css/app.css` aliases, which stay defined and
must resolve to the canonical tokens (e.g. `--panel*`/`--control-bg*` → `--surface*`,
`--muted` → `--text-muted`, `--line` → `--border`, `--warn` → `--warning`, `--accent*` →
`--primary*`/`--primary-hover`, `--accent-text` retained for text on primary). The palette
below is the intended spec; exact values may be refined in CSS if contrast checks require it,
but the light/dark character must not change: light = airy green-tinted off-white page, white
surfaces, deep-green primary; dark = green-black page, calmer (less glaring) green primary,
sage muted text.

| Token | Light | Dark |
|---|---|---|
| `--bg` | `#F5F7F5` (page) | `#0E1512` |
| `--surface` | `#FFFFFF` | `#16221B` |
| `--surface-2` | `#EDF2EE` | `#1C2A21` |
| `--text` | `#15231C` | `#E6EFE9` |
| `--text-muted` | `#5E6F66` | `#9DB3A6` (sage) |
| `--border` | `#D7E1DA` | `#2C3E34` |
| `--primary` | `#0B6B4F` | `#4CAF86` (calmer green) |
| `--primary-hover` | `#09573F` | `#6BC79C` |
| `--primary-soft` | `#E2F0E8` | `#1F3D30` |
| `--success` | `#16794C` | `#63C78F` |
| `--warning` | `#9A6700` | `#E8BC5A` |
| `--danger` | `#B42318` | `#FF8A7A` |
| `--info` | `#17637D` | `#82C7DC` |
| `--focus` | `#0B6B4F` | `#8FD6AE` |
| `--shadow` | `0 1px 2px rgba(11,43,32,.08), 0 8px 24px rgba(11,43,32,.08)` | `0 1px 2px rgba(0,0,0,.40), 0 8px 24px rgba(0,0,0,.35)` |

Persistence and application (frozen behaviour):

- Key: `localStorage["iiuc-theme"]` ∈ `light | dark | system`; missing/invalid ⇒ `system`
  (= `prefers-color-scheme: dark` ? dark : light). Device-local only; not a server setting.
- Applied **pre-paint**: a small inline head snippet on every page runs before body render,
  resolves the stored pref, and sets `document.documentElement.dataset.theme` to the resolved
  `light`/`dark` so there is no flash of the wrong theme.
- The same resolution sets `document.documentElement.style.colorScheme` and updates
  `<meta name="theme-color">` (`#F5F7F5` light / `#0E1512` dark).
- Runtime changes (Profile choice, or OS scheme change while pref is `system`) update
  `data-theme`/`color-scheme`/meta in place — no reload, no re-render of page content.

### 3. Carried-over decisions — do not re-decide

- **Default audience: Selected people.** Nobody is broadened silently; sharing with no
  recipients selected must prompt rather than fall back to a wider audience.
- **Audiences (exactly three UI labels):** "Students & teachers", "Teachers only",
  "Selected" (people). No `all_authenticated`/`campus` options in UI.
- **Directory = 39 curated places**, taxonomy of 8 categories in `places.js`: Academic
  buildings; Admin & services; Library & study; Food & shops; Worship & landmarks;
  Sports & outdoors; Halls & residence; Roads & getting around. (Geometry count in §4 is
  unchanged: all drawn features still render on the map; 39 is the directory count only.)
- **Junk denylist is directory-only:** denylisted/unnamed entries are excluded from the
  directory, search, home preview, and 3D rail — underlying geometry is still drawn,
  unlabelled. Denylisting is not deletion of map geometry.
- **Teacher = same user UI.** No teacher-only page, nav item, or feature is promised or
  built in v3; "teacher" remains a role value only (existing backend rooms/permissions).
- **Markers concept kept, separate from Places** (own table/flow/admin moderation).
  This supersedes the §5.4 recommendation to merge them into one Places concept.
- **Change-password = documented gap:** there is no change-password API; Profile must not
  fake a working form/button. Record the gap in UI/docs instead of implying it works.
- **Screenshots deferred:** no browser automation in this environment; QA is static +
  test-suite based, with visual screenshot checks explicitly out of scope (not "passed").

### 4. Updated phase checklist — v3 Phases 0–8

Status key: **done-in-v2** = shipped before v3 · **this pass** = v3 adds it · **gap** = known open item.

| Phase | Scope | Status |
|---|---|---|
| 0 | Audit + decision freeze (this doc; audiences, 39-place taxonomy, theme spec) | done-in-v2 (decisions) + this pass (v3 addendum freezes theme/renames) |
| 1 | Shell/nav cleanup: unified shell menus, badges removed, 3D nav fixed | done-in-v2 |
| 2 | Copy/declutter of public + user pages: banned jargon (§3), privacy once, Settings→Profile | done-in-v2 |
| 3 | Map workspace: category chips, directions, nearby, favourites; layer-count declutter | this pass |
| 4 | Sharing flow: Selected default + 3 audiences on Profile/Live Location | done-in-v2 |
| 5 | Directory curation: 39 places, 8 categories (`places.js`), junk denylist (directory-only) | done-in-v2 |
| 6 | Admin: list-first rebuild + "App settings" (v2); Places bulk curation + map picker + Site settings rename | done-in-v2, remainder this pass |
| 7 | Themes: Light/Dark/System tokens, `iiuc-theme` pre-paint apply, Profile theme choice | this pass |
| 8 | QA/docs/archive: tests, demo doc, archive (v2); screenshots and change-password API | done-in-v2; screenshots + change-password = **gap** |

Implementers: do not reopen §3 decisions or §2 token/persistence behaviour without a new
dated addendum to this file; refine palette values in CSS only within the §2 intent.

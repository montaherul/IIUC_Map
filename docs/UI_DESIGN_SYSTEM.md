# UI Design System — IIUC Live Campus Map

Status: **frozen baseline (Phase 0)**. This document records the UI as it is on
branch `montaherul` and freezes the rules later phases must follow. Anything
marked "current" is verified against the code; anything marked "target /
planned" is not yet implemented. Do not treat planned items as existing.

Canonical sources (read these before changing UI):

- Theme: `public/css/app.css` (`:root` tokens at `public/css/app.css:7`)
- Atlas stub (do not add rules): `public/css/atlas.css:1`
- Shell + nav logic: `renderShell` / `navItems` in `public/js/app.js:113`
- Page routes: `src/server.js:142`, `rust-backend/src/routes/pages.rs`, `vercel.json:7`

---

## 1. Page audit (current reality)

Every page loads Google Fonts (Inter + Space Grotesk) and `public/css/app.css`.
`public/css/atlas.css` is linked everywhere but is an **empty stub** kept only
so old `<link>` tags do not 404. Third-party CSS (Leaflet, MapLibre) is loaded
only where used.

| Page | Route(s) | Shell / nav / sidebar | Inline `<style>`? | `renderShell`? | Access |
|---|---|---|---|---|---|
| Index (`pages/index.html`) | `/` | `.app-shell` + sticky `.app-header` topbar (`#app-nav`, badges) + `.statusbar`; no sidebar; `.app-main` (max 1180px) | No | Yes — `renderShell()` | Public |
| Login (`pages/login.html`) | `/login` | Same app shell as index; no sidebar; two cards in `.grid-2` | No | Yes — `renderShell({ publicOnly: true })` | Public (signed-in users get a "continue" link) |
| Register (`pages/register.html`) | `/register` | Same app shell; no sidebar; single card, inline `max-width:720px` | No (one inline `style=` attr on the card) | Yes — `renderShell({ publicOnly: true })` | Public; server redirects to `/login?registration=disabled` when registration is off |
| User dashboard (`pages/dashboard.html`) | `/dashboard` | Custom `.dash` grid: `.app-sidebar` aside with `#side-nav` (filled by `renderShell`) + `.app-main.fluid`; **no topbar** | **Yes** — small block (`dashboard.html:14`, incl. its own 960px breakpoint) plus several inline `style=` attrs | Yes — `renderShell({ requireAuth: true })`; admins are then redirected to `/admin/dashboard` in page script | Signed-in student/teacher; admins redirected out; anonymous → `/login` |
| Map (`pages/map.html`) | `/map`; also served at `/profile`, `/settings`, `/live-location` | Bare `<header>` (generic `header` styles in `app.css`) with `nav.row` placeholder links; no sidebar; filter card stacked above `#map` | **Yes** — block at `map.html:15` (controls, legend, pins) plus inline `style=` attrs (incl. hex swatches) | Yes — bare `renderShell()` in try/catch | Public preview; live-location/API features are role-gated server-side |
| 3D map (`pages/map3d.html`) | `/map3d`, `/explore` | Fullscreen custom `.app-frame`: `.rail` aside (330px) + `.main-column` with own `.topbar` (`#app-nav` filled by `renderShell`), `.map-wrap`, details card; no site footer (by design — `renderShell` skips footer when `.app-frame` exists) | **Yes** — large block at `map3d.html:15` (rail, topbar, details, 900px/700px breakpoints, own `--mint`/`--blue` aliases) | Yes — bare `renderShell()` in try/catch | Public |
| Profile / Settings / Live-location stubs (`pages/profile.html`, `settings.html`, `live-location.html`) | Clean routes do **not** serve these files: `src/server.js:152`, `rust-backend/src/routes/pages.rs`, `vercel.json:15` all serve `map.html` instead | Stub files themselves use `.app-shell` + `.app-header` | No | Yes (in stub files) — then `location.replace('/map')` | Effectively the map page (public preview). Real profile/settings/live-location pages do not exist yet (Phase 5) |
| Admin dashboard (`pages/admin/dashboard.html`) | `/admin/dashboard` | Admin pattern below | No | **No** — own `api('/api/v1/auth/me')` + role check | Admin only |
| Admin users (`pages/admin/users.html`) | `/admin/users` | Admin pattern below | No | No (same as above) | Admin only |
| Admin campus (`pages/admin/campus.html`) | `/admin/campus` | Admin pattern below | No | No | Admin only |
| Admin markers (`pages/admin/markers.html`) | `/admin/markers` | Admin pattern below | No | No | Admin only |
| Admin categories (`pages/admin/categories.html`) | `/admin/categories` | Admin pattern below | No | No | Admin only |
| Admin locations (`pages/admin/locations.html`) | `/admin/locations` | Admin pattern below | No | No | Admin only |
| Admin logs (`pages/admin/logs.html`) | `/admin/logs` | Admin pattern below | No | No | Admin only |
| Admin settings (`pages/admin/settings.html`) | `/admin/settings` | Admin pattern below | No | No | Admin only |
| Admin system-health (`pages/admin/system-health.html`) | `/admin/system-health` | Admin pattern below | No | No | Admin only |

**Admin pattern (all 9 pages):** `body.admin-page > .app-shell` containing a
hard-coded `.admin-header` (page `<h1>`, `#session`, `.admin-actions` nav:
View site / Dashboard / Map / 3D Map / Logout), a hard-coded
`.admin-sidebar` (`.side-nav` with the 9 admin links, `aria-current` on the
current page), `.admin-main`, and a hard-coded `.admin-footer`. They do
**not** call `renderShell`. Server-side, `pageRequireAdmin`
(`src/server.js:136`) redirects anonymous users to `/login?reason=session`
and non-admins to `/map`; on Vercel (`vercel.json:18`) the rewrite has no
server guard, so protection there rests on the APIs plus each page's own
client-side role check.

**Known audit findings**

- Inline `<style>` remains on exactly 3 pages: `map.html`, `map3d.html`,
  `dashboard.html`. Moving these rules into `app.css` is in progress (Phase 1).
- CSS hrefs are inconsistent (`css/app.css` relative on public pages,
  `../css/app.css` on admin pages, `/css/app.css` absolute on stubs). All
  resolve; do not add new variants.
- Type sizes in `app.css` are currently mostly 9–11px (nav 10px, sidebar 11px,
  inputs/labels/tables 11px, eyebrow/brand-sub/table-head 9px, badges 10px).
  This violates the frozen type rules in §3 and is Phase 1 residual work.

## 2. Design tokens (frozen)

Single source of truth: `:root` in `public/css/app.css:7`. Actual current
values:

```css
color-scheme: dark;
--bg: #080d14;            --bg-2: #0d1823;         --bg2: #0d1823;
--panel: #101a27;         --panel-soft: #0c1723;   --panel-solid: #101a27;
--text: #edf5f5;          --muted: #8294a7;
--accent: #8cf0cf;        --accent-strong: #67c8b6; --accent-text: #09231e;
--info: #8aa7ff;          --warn: #f2c675;          --danger: #f08a8a;
--line: rgba(164, 190, 210, .13);
--focus: #8cf0cf;
--radius: 13px;           --radius-sm: 9px;         --radius-md: 11px;
                          --radius-lg: 15px;
--shadow: 0 18px 50px rgba(0, 0, 0, .35);
--sidebar-w: 240px;       --header-h: 68px;
--font-sans: 'Inter', system-ui, -apple-system, 'Segoe UI', sans-serif;
--font-display: 'Space Grotesk', 'Inter', sans-serif;
--font-mono: ui-monospace, SFMono-Regular, Menlo, monospace;
--control-bg: #0a131e;    --control-bg-2: #101d29;
--nav-text: #b5c9cc;      --nav-hover-bg: #17362f;  --accent-border: #71e4c355;
--cat-building: #2563eb;  --cat-building-fill: #3b82f6;
--cat-poi: #16a34a;       --cat-road: #f59e0b;      --cat-boundary: #22d3ee;
--space-1: 4px;           --space-2: 8px;           --space-3: 12px;
--space-4: 16px;          --space-5: 22px;
```

Notes: `--bg-2`/`--bg2` and `--panel`/`--panel-solid` are duplicate aliases
with identical values — keep both names working; do not add a third spelling.
Cards use `var(--radius-lg)` = **15px** today; record that, do not invent new
radii. `--radius` (13px) is the map container radius.

**Rules (frozen)**

1. **One theme file.** `public/css/app.css` is canonical. `atlas.css` stays an
   empty comment-only stub. No new per-page stylesheets.
2. **No per-page `<style>` blocks and no inline `style=` attributes** for
   layout/color/spacing after Phase 1 finishes (exceptions: none for new
   code; vendor Leaflet/MapLibre internals are not ours to restyle inline).
3. **No raw hex/rgb outside `app.css :root` tokens.** Component rules inside
   `app.css` should reference `var(--…)` tokens; the few literal colors still
   inside `app.css` component rules (hover text, gradients, swatches) are
   existing debt to tokenize, not a licence to add more. Map category colors
   must come from `--cat-*` tokens, not inline hex in markup.
4. New tokens are added to `:root` only, with a `--space-*`/`--radius-*`/
   `--cat-*` naming-consistent name. Never reuse a token name for a different
   value.

## 3. Typography, spacing, radius, dimensions

**Typography — frozen now (target; current `app.css` mostly violates it, see §1)**

- Base/body text: **15px**, Inter (`--font-sans`), line-height 1.45 (current).
- Nav / sidebar links: **14px**.
- Headings: Space Grotesk (`--font-display`) on every page, via `--font-display`.
- Nothing below **12px** anywhere except badges (`.badge`, currently 10px).
- This means the current 9px eyebrow/brand-sub/table-head, 10px nav/status,
  and 11px sidebar/input/label/table sizes must be raised in Phase 1. Mono
  (`--font-mono`) is for coordinates/keys/codes only.

**Spacing — frozen scale: 4 / 8 / 12 / 16 / 24 / 32**

Current tokens cover most of it: `--space-1:4px`, `--space-2:8px`,
`--space-3:12px`, `--space-4:16px`. Two known deviations to reconcile in
Phase 1 (recorded, not silently changed here): `--space-5` is **22px**, not
24px, and there is **no 32px token** yet. Use the scale above for all new
layout spacing; do not introduce off-scale values (10px, 14px, 18px… are
existing component internals, not new spacing).

**Radius (actual, frozen as-is):** `--radius-sm:9px` (buttons/inputs/nav),
`--radius-md:11px`, `--radius:13px` (map), `--radius-lg:15px` (cards). No new
radius values without adding a token first.

**Dimensions (actual current CSS)**

- Topbar/header: `min-height: var(--header-h)` = **68px**, sticky, padding
  `12px 22px`, blur backdrop (`app.css:81`). Map3d `.topbar` is 70px (60px ≤700px).
- Sidebar: `width: var(--sidebar-w)` = **240px**, padding `22px 14px`
  (`app.css:150`). Map3d rail is 330px (285px ≤900px) — workspace exception.
- Main: padding 22px, `max-width:1180px` centered; `.fluid` removes the cap.

**Target rules for later phases**

- Topbar = brand + status badges + account actions only; it must stop
  repeating the full nav list (Phase 2). Sidebar is the single nav source on
  app/admin pages.
- `--header-h` and `--sidebar-w` remain the only dimension tokens for shell
  layout; page-specific widths (map3d rail) live in the workspace rules, not
  as new global tokens.

## 4. Components

| Component | Exists now? | Notes |
|---|---|---|
| Topbar (`.app-header` / `header` / `.admin-header`) | Yes | Sticky, badge slots (`#badge-online/session/socket`); currently repeats nav links — fix planned Phase 2 |
| Sidebar + groups (`.app-sidebar`/`.admin-sidebar`, `.side-nav`) | Partial | Flat link lists only; grouped sections (Main/Campus/…) planned Phase 2. Admin sidebar has one `Admin` heading |
| Mobile drawer | Map3d only | `.rail.open` slide-over at ≤700px in `map3d.html` inline CSS. Generic app/admin drawer planned Phase 2 |
| Bottom nav | **No** | Planned Phase 2 |
| Buttons (`.button`, `.primary`, `.secondary`, `.danger`) | Yes | `app.css:199` |
| Inputs (`input`/`select`/`textarea`, `label`, `.form-grid`) | Yes | Focus ring via `--focus` |
| Cards (`.card`, `.stat`, `.health-card`, `.settings-kv`, `.hero`) | Yes | `--radius-lg` (15px) |
| Tables (`table`, `th`, `td`, `td.coords`) | Yes | Bare element styles; no wrapper component needed yet |
| Badges (`.badge` + `.ok/.warn/.err/.info`) | Yes | Sole exception to the 12px minimum |
| Notices (`.notice` + `IIUC.setNotice`/`noticeHtml`, `.status`) | Yes | `app.js:56` |
| Toasts | **No** | Planned (shell phase); today feedback is inline notices/status text |
| Modal / confirm dialog | **No** | No component; admin users/campus/categories use native `confirm()`. Styled modal planned later |
| Skeleton | **No** | Only `.spinner` + `.loading` text exist; skeleton loading planned later |
| Empty state (`.empty`) | Yes | Dashed panel; map3d has its own `.empty-note` in inline CSS (to be unified) |

Also existing shared utilities: `.skip-link`, `.sr-only`, `.statusbar`,
`.eyebrow`, `.grid`/`.grid-2`, `.row`/`.stack`/`.spread`/`.actions`,
`.stats`, `.list`, `.temp-pw`, `[hidden]` handling.

## 5. Layout rules per page type

- **Public** (index, map preview, map3d): app shell or fullscreen workspace;
  content column max 1180px (`app.css:164`) unless `.fluid`. No sidebar on
  index/login/register.
- **Auth** (login, register): current = normal app shell with card(s) in the
  1180px column (register card capped at 720px inline). Target (later phase):
  single centered column, one primary card; keep `publicOnly` shell behavior
  and the notices already in place.
- **App** (dashboard, future profile/settings/live-location): sidebar +
  fluid main. Dashboard today is a custom `.dash` grid (240px sidebar +
  1fr main, no topbar) — target is the standard shell (topbar + sidebar)
  from Phase 2, not a third one-off layout.
- **Admin**: `.admin-page` shell, `.admin-header`, `.admin-sidebar` (240px),
  `.admin-main` (currently capped at 1180px — wide tables/forms may need
  `.fluid` in Phase 6), `.admin-footer`. Admin pages should adopt
  `renderShell` (or an admin variant of it) in Phase 6 instead of duplicating
  session checks.
- **Map workspace** (map, map3d): map-first, panels overlaid/adjacent, never
  a stacked filter card above a small map. Map3d's rail + details-card is the
  reference pattern; the 2D map page does not follow it yet (Phase 3).

## 6. Navigation structure per role

Current truth is `navItems(user, cfg)` (`app.js:113`) plus hard-coded admin
sidebars. Target grouping is **Main / Campus / Account / Admin**; the flat
list below is what renders today, in group order:

- **Visitor (signed out):** Home `/`, Map `/map`, 3D Map `/map3d`, Login
  `/login`, Register `/register` (only when registration is enabled).
- **Student / teacher:** Dashboard `/dashboard`, Map `/map`, 3D Map
  `/map3d`, Live Location `/live-location`, Profile `/profile`,
  Settings `/settings`, plus Logout (topbar button). The last three
  currently land on the map page (see §1 stubs).
- **Admin:** Admin Dashboard `/admin/dashboard`, Map, 3D Map, Live Location,
  Profile, Settings, plus Logout. **Exactly one Admin entry**: the label
  comes from `roleHome()` (`app.js:107`, admin → `/admin/dashboard`) and
  there is no second hard-coded "Admin" link in the signed-in nav — the
  earlier duplicate is fixed. Inside admin pages only, the `.admin-sidebar`
  additionally lists all 9 admin sections.

**Rules (frozen)**

- Admin links are never rendered for non-admins: `navItems` emits no admin
  hrefs except via `roleHome`, and the user dashboard redirects admins out.
- Exactly one Admin entry in app navigation for admins; the 9-section set
  appears only in the admin sidebar.
- Grouped rendering (Main/Campus/Account/Admin headings) is Phase 2 work;
  the hrefs/labels above do not change when grouping lands.
- `aria-current="page"` marking (already in `renderShell`) is required on
  the active link in both topbar and sidebar.

## 7. Responsive rules

**Existing breakpoints (actual)**

| Where | Breakpoint | Behavior |
|---|---|---|
| `public/css/app.css:266` | `max-width: 860px` | Sidebar stacks above main, becomes `width:auto`; `.side-nav` wraps horizontally; topbar nav goes full-width; main padding 14px. Also `prefers-reduced-motion` disables spinner animation |
| `pages/dashboard.html:27` (inline) | `max-width: 960px` | Dashboard grid collapses to one column; map height 50vh. To be removed/moved in Phase 1 |
| `pages/map3d.html:48` (inline) | `max-width: 900px` | Rail narrows to 285px, details card 270px |
| `pages/map3d.html:49` (inline) | `max-width: 700px` | Rail becomes slide-over drawer (`.rail.open`, `#mobileMenu` shown); details card becomes bottom sheet (max-height 42%); map hints/status tag hidden; topbar 60px |

**Planned**

- **Phase 2:** generic mobile drawer (sidebar) + bottom nav for app/admin
  pages; consolidate shell behavior onto the single 860px breakpoint.
- **Phase 3:** map workspace panels (filter/layer/details) become
  collapsible overlays/drawers on small screens instead of stacked blocks;
  align the 700/900/960 breakpoints into the shell system.
- Until then, do not add new one-off breakpoints to pages.

## 8. Phase status (honest, updated 2026-12-15)

- [x] **Phase 0** — this document.
- [x] **Phase 1** — single merged CSS (`app.css` canonical, `atlas.css`
  empty stub), Google Fonts (Inter + Space Grotesk) on every page,
  duplicate "Admin" nav item fixed, typography raised to §3 (base 15px,
  nav/sidebar 14px, 12px floor except badges), and all page `<style>`
  blocks moved into `app.css` (no `<style>` remains in `public/pages/`).
  Residual: some pre-existing hex literals remain inside the 3D-map CSS
  gradients/dots where no token exists; category-dot inline `style=`
  backgrounds in `map3d.html` are data-driven.
- [x] **Phase 2** — `renderShell` public/app variants: app topbar = brand +
  status badges + user chip (no repeated link list), grouped sidebar
  (Main/Account, Admin group for admins, exactly one `/admin/dashboard`),
  mobile drawer (menu button, overlay, Esc, focus restore) and bottom
  nav. Admin pages adopted the shell in Phase 6.
- [x] **Phase 3** — map workspace: full-height layout, shell sidebar +
  campus panel (search/filters/layers/legend/lists/marker form),
  persistent live-sharing bar with state badge, full-bleed Leaflet map
  with floating tile controls, mobile bottom sheet (peek/half/full).
  All pre-existing JS ids preserved.
- [x] **Phase 4** — 3D map aligned as the documented fullscreen variant:
  shared tokens/components in the topbar/rail, ≥12px type (badge
  exceptions), 40px mobile tap targets, aria-expanded drawer, loading
  status semantics. MapLibre behavior unchanged.
- [x] **Phase 5** — real pages: landing/auth existed; user dashboard real;
  profile (read-only `me` data — no profile-update API exists), settings
  (account + sharing state, real prefs save only while sharing, stop),
  and live-location (full sharing controls mirroring the map) now serve
  at `/profile`, `/settings`, `/live-location` in Node, Rust, Vercel.
- [x] **Phase 6** — all 9 admin pages on the shell (`renderShell` app
  variant, grouped sidebar replaces hardcoded nav), toasts on mutations,
  modal confirms for destructive actions (delete/disable/reject),
  contained sticky-header tables, pending-approvals stat + alert on the
  admin dashboard. Native `prompt()` still used for reject reason and
  category edit fields.
- [~] **Phase 7** — code-level QA done 2026-12-15 (JS syntax on all
  pages, `npm test` 17/17, `npm run lint`, all routes 200/guards live,
  admin/student/location e2e flows pass). **Screenshots were not taken**
  (no browser automation in this environment) — visual verification at
  1440/1024/768/390 by a human is still required before calling the UI
  signed-off. Known gaps: no profile-edit API (read-only by design),
  member-since not in `/auth/me` payload, 3D CSS residual hex literals,
  native `prompt()` in two admin flows.

## 9. Baseline

`npm test` — **17/17 passed** on 2026-12-15 (verified by the team lead;
recorded here as the Phase 0 baseline). UI changes in later phases must not
regress this.

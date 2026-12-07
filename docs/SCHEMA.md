# Database Schema

SQLite database, WAL mode, foreign keys on. Baseline: `src/db/schema.sql`.
Migrations: `src/db/migrations/*.sql`, applied in filename order by
`npm run migrate`. `schema_migrations(name, applied_at)` records what ran.

## Tables

### `roles`
| Column | Type | Notes |
|---|---|---|
| `id` | INTEGER PK | autoincrement |
| `name` | TEXT UNIQUE | `admin`, `teacher`, `student` |

Seeded by the migrator.

### `users`
| Column | Type | Notes |
|---|---|---|
| `id` | INTEGER PK | |
| `email` | TEXT UNIQUE | lower-case unique index added in `0003_email_normalized_unique.sql` |
| `password_hash` | TEXT | bcrypt, cost 12 |
| `display_name` | TEXT | |
| `role_id` | INTEGER FK `roles.id` | |
| `is_active` | INTEGER | 0 blocks login/socket |
| `approval_status` | TEXT | `pending`/`approved`/`rejected`; default `approved` for existing rows |
| `approved_at` | TEXT | |
| `approved_by` | INTEGER FK `users.id` | |
| `rejection_reason` | TEXT | |
| `created_at`, `updated_at` | TEXT | ISO-8601 |

### `categories`
| Column | Type | Notes |
|---|---|---|
| `id` | INTEGER PK | |
| `name` | TEXT | unique with `kind` |
| `kind` | TEXT | `campus` or `marker` |
| `icon`, `colour`, `sort_order` | TEXT/TEXT/INTEGER | admin extensions (`0002_admin_extensions`) |
| `is_active` | INTEGER | |

### `campus_locations`
| Column | Type | Notes |
|---|---|---|
| `id` | INTEGER PK | |
| `name`, `description` | TEXT | |
| `latitude`, `longitude` | REAL | |
| `boundary_geojson` | TEXT | optional Polygon/MultiPolygon |
| `category_id` | INTEGER FK `categories.id` | |
| `source`, `verified_at` | TEXT | OSM provenance/verification |
| `is_verified`, `is_active` | INTEGER | |
| `created_by` | INTEGER FK `users.id` | |
| `created_at`, `updated_at` | TEXT | |

### `markers`
User-created points; owner or admin can modify/soft-delete.

### `campus_aliases`
`(entity_type, entity_id, alias)` search aliases with a unique constraint per
entity/alias; `is_active` toggled on soft delete.

### `campus_boundaries`
Verified campus boundary GeoJSON rows. Only verified/active rows should be
published.

### `sharing_preferences`
| Column | Type | Notes |
|---|---|---|
| `user_id` | INTEGER PK/FK `users.id` | one row per user |
| `is_sharing` | INTEGER | 0 when stopped/paused/expired |
| `audience` | TEXT | `none`, `students`, `teachers`, `all_authenticated`, `campus`, `selected` |
| `expires_at` | TEXT | nullable, server-bounded |
| `updated_at` | TEXT | |

### `location_audience_members`
Explicit recipients for `selected` sharing.

| Column | Type | Notes |
|---|---|---|
| `user_id` | INTEGER FK `users.id` | sharer |
| `viewer_id` | INTEGER FK `users.id` | allowed viewer |
| `created_at` | TEXT | |
| | | PK `(user_id, viewer_id)`, cascade delete |

### `live_locations`
One latest point per user (`user_id` PK). `recorded_at` older than 60 seconds is
stale; `expires_at` is also enforced. The background sweep deletes stale/expired
rows and removes them from clients.

### `audit_logs`
`actor_user_id`, `action`, `target_type`, `target_id`, `details` (redacted JSON),
`created_at`. Used by admin/user/location actions.

### `map_settings` / `settings`
Key/value stores for map/frontend settings and admin settings. Defaults are
seeded in `0003_plan2_search_map.sql` and `src/modules/settings/service.js`.
`0004_map_tiles.sql` upgrades legacy `{s}` OSM defaults to the HTTPS-only URL
without overwriting explicit operator values.

### `schema_migrations`
Applied migration filenames and timestamps.

## Relationships

```text
roles 1─* users 1─* markers
users 1─1 sharing_preferences
users 1─1 live_locations
users 1─* location_audience_members (as sharer or viewer)
categories 1─* campus_locations
categories 1─* markers
users 1─* campus_aliases/campus_boundaries (creator/verifier)
users 1─* audit_logs
```

## Migration order

1. `0001_baseline` (schema.sql)
2. `0002_admin_extensions` — category icon/colour/sort, `settings`
3. `0002_plan2_validation` — enforced audience check, boundary column
4. `0003_email_normalized_unique` — case-insensitive unique email
5. `0003_plan2_search_map` — aliases, boundaries, map settings
6. `0004_map_tiles` — compliant tile defaults
7. `0005_approval_selected_audience` — approval fields, selected recipients

## Rules

- Server-generated timestamps only; never trust client timestamps.
- Never store raw passwords, tokens, or cookies. Audit details are redacted.
- Soft-delete user content (`is_active=0`); only live locations are hard-deleted.
- Selected recipients require an approved, active, different user.
- Disabling/rejecting a user removes their live point and stops sharing.

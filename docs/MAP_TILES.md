# Base Map Tiles and Provider Policy

The map is a normal interactive Leaflet map. It must remain compliant with each
tile provider's usage policy: no bulk downloads, no prefetching, no offline
seeding, no cache busting, and no hiding or altering attribution.

## Default and alternate providers

| Provider id | Label | Tile URL | Policy |
|---|---|---|---|
| `osm-standard` (default) | OpenStreetMap Standard | `https://tile.openstreetmap.org/{z}/{x}/{y}.png` | Best-effort interactive use, valid browser Referer, visible attribution. |
| `osm-de` | OpenStreetMap Germany | `https://tile.openstreetmap.de/{z}/{x}/{y}.png` | Non-commercial embedding with per-IP rate limiting; visible attribution. |

OpenStreetMap France is intentionally **not** included: its policy requires the
application to be publicly accessible without login, which conflicts with this
role-gated campus app.

## Why the earlier 403 happened

Helmet's default `Referrer-Policy: no-referrer` stripped the `Referer` header
from cross-origin tile requests. `tile.openstreetmap.org` blocks requests
without a Referer. The app now sets `strict-origin-when-cross-origin`, which
sends the page origin to cross-origin hosts while keeping full paths private.
See `docs/TILE_403_ROOT_CAUSE.md`.

## Configuration

| Variable | Purpose | Default |
|---|---|---|
| `TILE_PROVIDER` | Selected provider id | `osm-standard` |
| `TILE_ERROR_THRESHOLD` | Consecutive tile errors before fallback | `6` |
| `TILE_PROVIDERS_JSON` | Add/override providers (JSON object or array) | empty |
| `TILE_URL_TEMPLATE` | Override the selected provider URL | built-in |
| `TILE_ATTRIBUTION` | Override selected provider attribution | built-in |
| `TILE_MIN_ZOOM`, `TILE_MAX_ZOOM` | Override selected provider zoom range | built-in |

Custom providers must use HTTPS (HTTP is accepted only for localhost), include
`{z}/{x}/{y}`, must not use the legacy `{s}` token, and must provide visible
attribution. Invalid providers are ignored with a server warning rather than
breaking the map. Only add providers whose policy allows this app's usage.

Example: add a self-hosted or policy-compliant provider.

```bash
TILE_PROVIDER=osm-de
TILE_PROVIDERS_JSON={"campus":{"id":"campus","label":"Campus tiles","urlTemplate":"https://tiles.example.edu/{z}/{x}/{y}.png","attribution":"&copy; Example University","maxZoom":20,"policyUrl":"https://tiles.example.edu/policy"}}
```

## Client failure handling

- After 6 consecutive tile errors the base layer is removed and a local canvas
  fallback grid is shown.
- Campus GeoJSON, markers, and live-user overlays stay visible.
- Tiles are not retried automatically; the user must press **Retry tiles**.
- The selected provider is remembered in `localStorage`.
- The provider dropdown and **Usage policy** link are always available.

## Attribution

Attribution is rendered by Leaflet in the map corner and changes with the
selected provider. Campus GeoJSON data is © OpenStreetMap contributors under
ODbL 1.0; see `data/IIUC_CAMPUS_PROVENANCE.md`.

## Production note

A course/demo deployment should not depend on volunteer OSM infrastructure at
scale. For real production traffic, configure a dedicated commercial or
institution-hosted tile service via `TILE_PROVIDER`/`TILE_URL_TEMPLATE` and
follow that provider's policy.

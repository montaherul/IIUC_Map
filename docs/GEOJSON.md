# Campus GeoJSON Contract

Source file: `data/iiuc-campus.geojson`
Seeder: `scripts/seed-iiuc-campus.js`
Provenance: `data/IIUC_CAMPUS_PROVENANCE.md`

## Format

A standard GeoJSON `FeatureCollection`:

```json
{
  "type": "FeatureCollection",
  "features": [
    {
      "type": "Feature",
      "geometry": { "type": "Polygon", "coordinates": [[[91.72, 22.49], "..."]] },
      "properties": {
        "osmType": "way",
        "osmId": 169724542,
        "name": "IIUC Central Mosque",
        "kind": "building",
        "category": "Buildings",
        "source": "OpenStreetMap way/169724542",
        "description": "Building: yes; Amenity: place_of_worship; Religion: muslim"
      }
    }
  ]
}
```

Geometry types: `Polygon` (138), `LineString` (38), `Point` (7); 183 features
total. Coordinates are WGS84 `[longitude, latitude]` per the GeoJSON spec.

## Property rules

| Property | Required | Rules |
|---|---|---|
| `osmType` | yes | `way` or `node` |
| `osmId` | yes | positive integer OSM element id |
| `name` | nullable | OSM `name` only; `null` when unnamed. No invented names |
| `kind` | yes | `building`, `road`, or `poi` |
| `category` | yes | `Buildings`, `Roads & Paths`, or `Campus Facilities` |
| `source` | yes | `OpenStreetMap way/<id>` or `OpenStreetMap node/<id>` |
| `description` | optional | Generated from OSM tags only |

## Seeding

```bash
npm run migrate
npm run seed:campus
```

The seed is idempotent: it deletes only rows whose `source` starts with
`OpenStreetMap ` and re-inserts the snapshot. It leaves user-created rows alone,
sets `is_verified=0`, `is_active=1`, and stores the full geometry in
`campus_locations.boundary_geojson`. `latitude`/`longitude` are label anchors
(point coordinate, line midpoint, or polygon centroid), not surveyed entrances.

## Rebuilding from OSM

```bash
curl -L "https://api.openstreetmap.org/api/0.6/map?bbox=91.7182,22.4894,91.7305,22.5001" -o iiuc_map.osm
node scripts/build-iiuc-campus-geojson.js iiuc_map.osm
npm run seed:campus
```

## Attribution

Map data © OpenStreetMap contributors, ODbL 1.0. Attribution must remain
visible wherever the data or rendered map is published. See
`data/IIUC_CAMPUS_PROVENANCE.md` for the full methodology, filters, counts, and
known approximations.

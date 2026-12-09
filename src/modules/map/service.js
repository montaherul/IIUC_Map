'use strict';

const fs = require('fs');
const path = require('path');
const config = require('../../config/env');

const GEOJSON_PATH = path.join(config.root, 'data', 'iiuc-campus.geojson');
const DEFAULT_HEIGHT_M = 9;
const DEFAULT_ZOOM = 16;
const ATTRIBUTION = '&copy; OpenStreetMap contributors';
const LICENSE = 'ODbL-1.0';

let cached = null;

function featureId(feature, index) {
  const props = (feature && feature.properties) || {};
  if (props.osmType && props.osmId) return `${props.osmType}/${props.osmId}`;
  return `feature/${index}`;
}

function walkCoordinates(coords, visit) {
  if (!Array.isArray(coords)) return;
  if (typeof coords[0] === 'number' && typeof coords[1] === 'number') {
    visit(coords[0], coords[1]);
    return;
  }
  for (const item of coords) walkCoordinates(item, visit);
}

function bboxOfGeometry(geometry) {
  if (!geometry || !geometry.coordinates) return null;
  let minLng = Infinity;
  let minLat = Infinity;
  let maxLng = -Infinity;
  let maxLat = -Infinity;
  walkCoordinates(geometry.coordinates, (lng, lat) => {
    if (!Number.isFinite(lng) || !Number.isFinite(lat)) return;
    if (lng < minLng) minLng = lng;
    if (lat < minLat) minLat = lat;
    if (lng > maxLng) maxLng = lng;
    if (lat > maxLat) maxLat = lat;
  });
  if (!Number.isFinite(minLng) || !Number.isFinite(minLat)) return null;
  return [minLng, minLat, maxLng, maxLat];
}

function centerOfBbox(bbox) {
  return [(bbox[0] + bbox[2]) / 2, (bbox[1] + bbox[3]) / 2];
}

function mergeBbox(target, bbox) {
  if (!bbox) return target;
  if (!target) return bbox.slice();
  return [
    Math.min(target[0], bbox[0]),
    Math.min(target[1], bbox[1]),
    Math.max(target[2], bbox[2]),
    Math.max(target[3], bbox[3]),
  ];
}

function loadGeojson() {
  if (cached) return cached;

  const raw = fs.readFileSync(GEOJSON_PATH, 'utf8');
  const geojson = JSON.parse(raw);
  if (!geojson || geojson.type !== 'FeatureCollection' || !Array.isArray(geojson.features)) {
    throw new Error('Campus GeoJSON must be a FeatureCollection.');
  }

  const stat = fs.statSync(GEOJSON_PATH);
  const counts = { total: geojson.features.length, buildings: 0, roads: 0, facilities: 0, named: 0 };
  let bounds = null;

  geojson.features.forEach((feature, index) => {
    const props = feature.properties || {};
    const kind = String(props.kind || '').toLowerCase();
    if (kind === 'building') counts.buildings += 1;
    else if (kind === 'road') counts.roads += 1;
    else if (kind === 'poi') counts.facilities += 1;
    if (props.name) counts.named += 1;

    const bbox = bboxOfGeometry(feature.geometry);
    bounds = mergeBbox(bounds, bbox);
    feature.__iiucId = featureId(feature, index);
  });

  const center = bounds ? centerOfBbox(bounds) : [22.495154, 91.724368];

  cached = {
    geojson,
    metadata: {
      source: 'data/iiuc-campus.geojson',
      sourceFormat: 'GeoJSON',
      license: LICENSE,
      attribution: ATTRIBUTION,
      updatedAt: stat.mtime.toISOString(),
      sizeBytes: stat.size,
      counts,
      bounds,
      center,
      defaultZoom: DEFAULT_ZOOM,
      heightMode: 'estimated',
      defaultHeightM: DEFAULT_HEIGHT_M,
      geometryNote:
        'Building footprints come from OpenStreetMap. Height is not present in the source data, so 3D heights are estimated at 9 m and must not be presented as measured values.',
    },
  };
  return cached;
}

function getGeojson() {
  return loadGeojson().geojson;
}

function getMetadata() {
  return loadGeojson().metadata;
}

function searchFeatures(query, limit = 20) {
  const term = String(query || '').trim().toLowerCase();
  if (!term) return [];

  const results = [];
  for (const feature of getGeojson().features) {
    const props = feature.properties || {};
    const name = String(props.name || '');
    const category = String(props.category || '');
    const description = String(props.description || '');
    const haystack = `${name} ${category} ${description} ${props.kind || ''}`.toLowerCase();
    if (!haystack.includes(term)) continue;

    const bbox = bboxOfGeometry(feature.geometry);
    if (!bbox) continue;
    const center = centerOfBbox(bbox);
    results.push({
      id: feature.__iiucId,
      name: name || `Unnamed ${props.kind || 'feature'}`,
      kind: props.kind || 'feature',
      category,
      description,
      source: props.source || '',
      center,
      bbox,
      score: name.toLowerCase() === term ? 0 : name.toLowerCase().startsWith(term) ? 1 : name ? 2 : 3,
    });
  }

  results.sort((a, b) => a.score - b.score || a.name.localeCompare(b.name));
  return results.slice(0, Math.max(1, Math.min(Number(limit) || 20, 50)));
}

module.exports = {
  GEOJSON_PATH,
  DEFAULT_HEIGHT_M,
  getGeojson,
  getMetadata,
  searchFeatures,
  bboxOfGeometry,
  centerOfBbox,
};

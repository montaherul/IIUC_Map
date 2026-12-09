'use strict';

const express = require('express');
const config = require('../../config/env');
const { toPublicTileConfig } = require('../../config/mapTiles');
const { ok } = require('../../utils/http');
const service = require('./service');

const router = express.Router();

router.get('/config', (_req, res) => {
  const metadata = service.getMetadata();
  ok(res, {
    map: {
      center: metadata.center,
      zoom: metadata.defaultZoom,
      bounds: metadata.bounds,
      minZoom: 13,
      maxZoom: 19,
      pitch: 0,
      bearing: 0,
    },
    data: metadata,
    tiles: toPublicTileConfig(config.tiles),
  });
});

router.get('/geojson', (_req, res) => {
  const metadata = service.getMetadata();
  res.setHeader('Cache-Control', 'public, max-age=300');
  ok(res, {
    geojson: service.getGeojson(),
    metadata,
  });
});

router.get('/search', (req, res) => {
  const query = String((req.query && req.query.q) || '').trim();
  if (!query) return ok(res, { items: [], query, total: 0 });
  const items = service.searchFeatures(query, req.query.limit);
  return ok(res, { items, query, total: items.length });
});

module.exports = router;

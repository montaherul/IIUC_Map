(function () {
  'use strict';

  var JUNK_NAMES = {
    'meow': true,
    'department of all': true,
    'allahr dan hotel': true,
    'international islamic university chittagong': true,
  };

  function cleanName(name) {
    if (name == null) return '';
    var s = String(name).trim();
    s = s
      .replace(/\bExtention\b/gi, 'Extension')
      .replace(/\bShaheeed\b/gi, 'Shaheed')
      .replace(/\bStaffs\b/gi, 'Staff')
      .replace(/\biiuc\b/gi, 'IIUC');
    if (s) s = s.charAt(0).toUpperCase() + s.slice(1);
    s = s.replace(/\s+/g, ' ').trim();
    if (s.length > 45 && s.indexOf(',') >= 0) {
      s = s.slice(0, s.indexOf(',')).trim();
    }
    if (s.length > 45) {
      var parenIdx = s.indexOf(' (');
      if (parenIdx >= 20) {
        s = s.slice(0, parenIdx).trim();
      }
    }
    if (s.length > 45) {
      // Last resort: cap at a word boundary within 45 chars (no mid-word cuts).
      var cut = s.slice(0, 45);
      var lastSpace = cut.lastIndexOf(' ');
      if (lastSpace >= 20) cut = cut.slice(0, lastSpace);
      s = cut.trim();
    }
    return s;
  }

  function rawProps(p) {
    return (p && p.properties && typeof p.properties === 'object') ? p.properties : null;
  }

  function getName(p) {
    if (!p || typeof p !== 'object') return '';
    var props = rawProps(p);
    return (props && (props.name || props.title)) || p.name || p.title || '';
  }

  function getKind(p) {
    if (!p || typeof p !== 'object') return '';
    var props = rawProps(p);
    return String((props && props.kind) || p.kind || '').trim().toLowerCase();
  }

  // Prefer original source category fields over a previously normalized
  // top-level `category` (student category), so re-curating stays stable.
  function getCategory(p) {
    if (!p || typeof p !== 'object') return '';
    var props = rawProps(p);
    return (props && (props.category_name || props.category))
      || p.category_name
      || p.category
      || '';
  }

  function parseMaybe(value) {
    if (!value) return null;
    if (typeof value === 'string') {
      try { return JSON.parse(value); } catch (_) { return null; }
    }
    return (typeof value === 'object') ? value : null;
  }

  function derivedKind(p) {
    var kind = getKind(p);
    if (kind) return kind;
    var cat = String(getCategory(p) || '').trim().toLowerCase();
    if (isRoadCategory(cat)) return 'road';
    if (/\bbuildings?\b/.test(cat)) return 'building';
    var geo = parseMaybe(p && (p.geometry || p.geojson || p.boundary_geojson || p.boundaryGeoJson));
    if (geo && geo.type === 'Feature') geo = geo.geometry;
    if (geo) {
      if (geo.type === 'Polygon' || geo.type === 'MultiPolygon') return 'building';
      if (geo.type === 'LineString' || geo.type === 'MultiLineString') return 'road';
      if (geo.type === 'Point' || geo.type === 'MultiPoint') return 'poi';
    }
    return 'poi';
  }

  function isRoadCategory(cat) {
    var c = String(cat || '').trim().toLowerCase();
    if (!c || c === 'roads & getting around') return false;
    return /^roads?\b/.test(c);
  }

  function isDirectoryPlace(p) {
    if (!p || typeof p !== 'object') return false;
    var cleaned = cleanName(getName(p));
    if (!cleaned) return false;
    if (/^unnamed\b/i.test(cleaned)) return false;
    if (JUNK_NAMES[cleaned.toLowerCase()]) return false;
    if (getKind(p) === 'road') return false;
    if (isRoadCategory(getCategory(p))) return false;
    return true;
  }

  // Keyword matching uses the primary name (before any ", <address>" suffix),
  // so e.g. "IIUC Flower Nursery, Central Mosque Rd, ..." is not a mosque.
  function primaryName(p) {
    var cleaned = cleanName(getName(p));
    var idx = cleaned.indexOf(',');
    return idx >= 0 ? cleaned.slice(0, idx).trim() : cleaned;
  }

  function studentCategory(p) {
    var name = primaryName(p).toLowerCase();

    if (/(library|study|\bbooks?\b)/.test(name)) return 'Library & study';
    if (/(mosque|minar)/.test(name)) return 'Worship & landmarks';
    if (/(hostel|dormitory|residence|\bhall\b)/.test(name)) return 'Halls & residence';
    if (/(cafeteria|canteen|\bcafe\b|restaurant|\bfood\b|hotel|\bshops?\b|\bstore\b)/.test(name)) return 'Food & shops';
    if (/(playground|play\s*field|\bsports?\b|stadium|\bgym\b|\bfield\b|\bground\b|\bcourt\b)/.test(name)) return 'Sports & outdoors';
    if (/(\bgate\b|\bbridge\b|parking|\btransport\b|\bbus\b|\broad\b)/.test(name)) return 'Roads & getting around';
    if (/(admin|office|reception|\bbank\b|admission)/.test(name)) return 'Admin & services';
    if (/(medical|clinic|health)/.test(name)) return 'Admin & services';

    var kind = derivedKind(p);
    if (kind === 'building') return 'Academic buildings';
    if (kind === 'road') return 'Roads & getting around';
    return 'Admin & services';
  }

  function pairToLatLng(pair) {
    if (!Array.isArray(pair) || pair.length < 2) return null;
    var lng = Number(pair[0]);
    var lat = Number(pair[1]);
    if (!Number.isFinite(lat) || !Number.isFinite(lng)) return null;
    return { latitude: lat, longitude: lng };
  }

  function firstPair(coords) {
    if (!Array.isArray(coords) || !coords.length) return null;
    if (typeof coords[0] === 'number' && typeof coords[1] === 'number') return pairToLatLng(coords);
    for (var i = 0; i < coords.length; i += 1) {
      var found = firstPair(coords[i]);
      if (found) return found;
    }
    return null;
  }

  function coordFromGeometry(geo) {
    if (!geo || typeof geo !== 'object') return null;
    if (geo.type === 'Feature') return coordFromGeometry(geo.geometry);
    if (geo.type === 'GeometryCollection') {
      var geoms = Array.isArray(geo.geometries) ? geo.geometries : [];
      for (var i = 0; i < geoms.length; i += 1) {
        var found = coordFromGeometry(geoms[i]);
        if (found) return found;
      }
      return null;
    }
    var coords = geo.coordinates;
    if (!Array.isArray(coords) || !coords.length) return null;

    if (geo.type === 'Point' || geo.type === 'MultiPoint') return pairToLatLng(coords[0]) || firstPair(coords);
    if (geo.type === 'LineString') return pairToLatLng(coords[0]);
    if (geo.type === 'MultiLineString') return Array.isArray(coords[0]) ? pairToLatLng(coords[0][0]) : null;
    if (geo.type === 'Polygon') {
      var bestRing = null;
      coords.forEach(function (ring) {
        if (Array.isArray(ring) && ring.length && (!bestRing || ring.length < bestRing.length)) bestRing = ring;
      });
      return bestRing ? pairToLatLng(bestRing[0]) : null;
    }
    if (geo.type === 'MultiPolygon') {
      var smallest = null;
      coords.forEach(function (polygon) {
        if (!Array.isArray(polygon)) return;
        polygon.forEach(function (ring) {
          if (Array.isArray(ring) && ring.length && (!smallest || ring.length < smallest.length)) smallest = ring;
        });
      });
      return smallest ? pairToLatLng(smallest[0]) : null;
    }
    return firstPair(coords);
  }

  function firstCoordinate(p) {
    if (!p || typeof p !== 'object') return null;
    var candidates = [p.geometry, p.geojson, p.boundary_geojson, p.boundaryGeoJson];
    var props = rawProps(p);
    if (props) candidates.push(props.geometry, props.geojson);
    for (var i = 0; i < candidates.length; i += 1) {
      var geo = parseMaybe(candidates[i]);
      var coord = geo ? coordFromGeometry(geo) : null;
      if (coord) return coord;
    }
    return null;
  }

  function firstFiniteNumber(values) {
    for (var i = 0; i < values.length; i += 1) {
      var v = values[i];
      if (v == null || v === '') continue;
      var n = Number(v);
      if (Number.isFinite(n)) return n;
    }
    return null;
  }

  function normalizeKey(displayName) {
    return String(displayName || '')
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, ' ')
      .trim()
      .replace(/\s+/g, ' ');
  }

  function curate(list) {
    if (!Array.isArray(list)) return [];
    var seen = {};
    var out = [];

    list.forEach(function (p) {
      if (!isDirectoryPlace(p)) return;
      var displayName = cleanName(getName(p));
      // Dedupe key only (display name unchanged): drop a trailing ", IIUC"
      // and everything from the first comma onward, so
      // "Female Academic Zone" and "Female Academic Zone, IIUC" dedupe to one.
      var key = normalizeKey(displayName.toLowerCase().replace(/,\s*iiuc\s*$/, '').split(',')[0]);
      if (!key || seen[key]) return;
      seen[key] = true;

      var props = rawProps(p);
      var latitude = firstFiniteNumber([
        p.latitude, p.lat,
        props && props.latitude, props && props.lat,
      ]);
      var longitude = firstFiniteNumber([
        p.longitude, p.lng, p.lon,
        props && props.longitude, props && props.lng, props && props.lon,
      ]);
      if (latitude == null || longitude == null) {
        var coord = firstCoordinate(p);
        if (coord) {
          if (latitude == null) latitude = coord.latitude;
          if (longitude == null) longitude = coord.longitude;
        }
      }

      var student = studentCategory(p);
      var item = Object.assign({}, p);
      item.name = displayName;
      item.category = student;
      item.latitude = latitude;
      item.longitude = longitude;
      item.kind = derivedKind(p);
      item._displayName = displayName;
      item._studentCategory = student;
      out.push(item);
    });

    return out;
  }

  function importantPlaces(list, n) {
    var curated = curate(list);
    var limit = (n == null) ? curated.length : Math.max(0, Math.floor(Number(n)) || 0);
    if (!limit) return [];

    var picked = [];
    var used = {};
    function take(pattern) {
      for (var i = 0; i < curated.length && picked.length < limit; i += 1) {
        var item = curated[i];
        if (used[i]) continue;
        var name = String(item._displayName || item.name || '').split(',')[0].trim().toLowerCase();
        if (pattern.test(name)) {
          used[i] = true;
          picked.push(item);
        }
      }
    }

    take(/library/);
    take(/mosque/);
    take(/gate/);
    take(/academic|central/);

    for (var j = 0; j < curated.length && picked.length < limit; j += 1) {
      if (!used[j]) picked.push(curated[j]);
    }
    return picked.slice(0, limit);
  }

  var api = {
    cleanName: cleanName,
    isDirectoryPlace: isDirectoryPlace,
    studentCategory: studentCategory,
    curate: curate,
    importantPlaces: importantPlaces,
  };

  var root = (typeof window !== 'undefined') ? window : globalThis;
  root.IIUCPlaces = api;
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
})();

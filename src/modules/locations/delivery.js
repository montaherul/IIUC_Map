'use strict';
const { getSelectedViewerIds } = require('./service');

function userRoom(userId) {
  return `user:${Number(userId)}`;
}

function audienceRoom(audience) {
  return `aud:${audience}`;
}

/**
 * Broadcast a live point using the audience persisted on the server. The client
 * never chooses the delivery target.
 *
 * `selected` is delivered only to the personal rooms of the explicitly chosen
 * viewers. It is never broadcast to a shared `aud:selected` room.
 */
async function emitLocationUpdate(io, user, loc, prefs) {
  if (!io || !prefs || !prefs.is_sharing) return;
  const audience = prefs.audience;
  if (!audience || audience === 'none') return;
  if (!loc) return;

  const event = {
    userId: user.id,
    displayName: user.display_name,
    role: user.role,
    audience,
    latitude: loc.latitude,
    longitude: loc.longitude,
    accuracy: loc.accuracy,
    recordedAt: loc.recorded_at || loc.recordedAt,
    expiresAt: prefs.expires_at || null,
  };

  if (audience === 'selected') {
    const viewerIds = await getSelectedViewerIds(user.id);
    for (const viewerId of viewerIds) {
      io.to(userRoom(viewerId)).emit('location:updated', event);
    }
    return;
  }

  io.to(audienceRoom(audience)).emit('location:updated', event);
}

function emitLocationRemoved(io, userId, reason) {
  if (!io) return;
  io.emit('location:removed', { userId: Number(userId), reason: reason || undefined });
}

module.exports = { userRoom, audienceRoom, emitLocationUpdate, emitLocationRemoved };

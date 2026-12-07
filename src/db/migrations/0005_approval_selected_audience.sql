-- 0005: registration approval + explicit selected-audience recipients.
-- Existing accounts are treated as approved so upgrades do not lock anyone out.

ALTER TABLE users ADD COLUMN approval_status TEXT NOT NULL DEFAULT 'approved';
ALTER TABLE users ADD COLUMN approved_at TEXT;
ALTER TABLE users ADD COLUMN approved_by INTEGER REFERENCES users(id);
ALTER TABLE users ADD COLUMN rejection_reason TEXT;

CREATE INDEX IF NOT EXISTS idx_users_approval ON users(approval_status);

CREATE TABLE IF NOT EXISTS location_audience_members (
  user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  viewer_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  created_at TEXT NOT NULL,
  PRIMARY KEY (user_id, viewer_id)
);

CREATE INDEX IF NOT EXISTS idx_location_audience_viewer ON location_audience_members(viewer_id);

-- Uploaded profile pictures (admin), served by GET /profiles/:id/avatar. Account-level, like profile.
-- Bytes live here for now; S3 may replace this table later (all access goes through src/admin/avatar.rs).
-- profile.avatar stays players/<id>.jpg (the webapp's bundled picture) until a picture is uploaded, then
-- becomes /profiles/<id>/avatar?v=<version>.
CREATE TABLE profile_avatar (
    profile_id   text PRIMARY KEY REFERENCES profile (id) ON DELETE CASCADE,
    content_type text NOT NULL CHECK (content_type IN ('image/jpeg', 'image/png', 'image/webp')),
    bytes        bytea NOT NULL,
    updated_at   timestamptz NOT NULL DEFAULT now()
);

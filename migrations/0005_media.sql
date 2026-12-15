-- 0005: 媒体（封面 / 正文配图）

CREATE TABLE media (
    id         text PRIMARY KEY,
    owner_id   text NOT NULL REFERENCES users (id),
    file_name  text NOT NULL,
    mime       text NOT NULL CHECK (mime IN ('image/png', 'image/jpeg', 'image/webp', 'image/gif')),
    size_bytes bigint NOT NULL CHECK (size_bytes > 0),
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX media_owner_idx ON media (owner_id, created_at DESC);

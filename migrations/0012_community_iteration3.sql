-- 0012: 社区迭代 3（封禁 / 禁言）

CREATE TABLE community_bans (
    community_id text NOT NULL REFERENCES communities (id) ON DELETE CASCADE,
    user_id      text NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    banned       boolean NOT NULL DEFAULT false,
    muted_until  timestamptz,
    reason       text NOT NULL DEFAULT '',
    banned_by    text NOT NULL REFERENCES users (id),
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (community_id, user_id),
    CHECK (banned OR muted_until IS NOT NULL)
);

CREATE INDEX community_bans_active_idx
    ON community_bans (community_id, banned);

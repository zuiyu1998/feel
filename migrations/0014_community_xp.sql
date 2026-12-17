-- 0014: 社区贡献经验、自动升级与自动发徽章

CREATE TABLE community_xp_events (
    id           bigserial PRIMARY KEY,
    community_id text NOT NULL REFERENCES communities (id) ON DELETE CASCADE,
    user_id      text NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    kind         text NOT NULL CHECK (kind IN ('work', 'like', 'comment', 'active')),
    ref_id       text NOT NULL,
    amount       integer NOT NULL CHECK (amount > 0),
    created_at   timestamptz NOT NULL DEFAULT now(),
    UNIQUE (community_id, user_id, kind, ref_id)
);

CREATE INDEX community_xp_events_community_user_idx
    ON community_xp_events (community_id, user_id, created_at DESC);

CREATE TABLE community_member_xp (
    community_id text NOT NULL REFERENCES communities (id) ON DELETE CASCADE,
    user_id      text NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    xp           bigint NOT NULL DEFAULT 0 CHECK (xp >= 0),
    level        smallint NOT NULL DEFAULT 1 CHECK (level BETWEEN 1 AND 20),
    updated_at   timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (community_id, user_id)
);

CREATE INDEX community_member_xp_community_idx
    ON community_member_xp (community_id, xp DESC);

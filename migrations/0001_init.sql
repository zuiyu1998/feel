-- 0001_init: Feel 数据模型（依据 docs/design/system-design.md §3）
-- 全部时间使用 timestamptz（UTC 存储）；ID 为 text，便于契约中的短 ID 与 UUID 前缀并存。

CREATE TABLE communities (
    id         text PRIMARY KEY,
    name       text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE users (
    id                  text PRIMARY KEY,
    nickname            text NOT NULL,
    initial             text NOT NULL,
    avatar_color        text NOT NULL,
    community_id        text NOT NULL REFERENCES communities (id),
    last_active_at      timestamptz NOT NULL DEFAULT now(),
    comment_count       integer NOT NULL DEFAULT 0,
    replies_received    integer NOT NULL DEFAULT 0,
    nickname_changed_at timestamptz,
    created_at          timestamptz NOT NULL DEFAULT now()
);

-- 昵称全局唯一，按小写比较（A-01 自动建号依赖该约束判重）
CREATE UNIQUE INDEX users_nickname_uidx ON users (lower(nickname));
CREATE INDEX users_members_idx ON users (community_id, last_active_at DESC);

-- 登录身份：手机号与用户的映射。契约不暴露手机号，因此单独成表。
CREATE TABLE user_identities (
    user_id    text PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    phone      text NOT NULL UNIQUE,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TYPE work_kind AS ENUM ('article', 'video');
CREATE TYPE work_status AS ENUM ('draft', 'published');

CREATE TABLE works (
    id               text PRIMARY KEY,
    author_id        text NOT NULL REFERENCES users (id),
    community_id     text NOT NULL REFERENCES communities (id),
    title            text NOT NULL,
    body             text NOT NULL DEFAULT '',
    kind             work_kind NOT NULL,
    status           work_status NOT NULL DEFAULT 'draft',
    cover_color      text NOT NULL,
    cover_url        text,
    duration_seconds integer,
    published_at     timestamptz,
    updated_at       timestamptz NOT NULL DEFAULT now(),
    created_at       timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT works_published_at_chk
        CHECK (status <> 'published' OR published_at IS NOT NULL),
    CONSTRAINT works_video_duration_chk
        CHECK (kind <> 'video' OR duration_seconds IS NOT NULL)
);
CREATE INDEX works_community_idx ON works (community_id, status, published_at DESC);
CREATE INDEX works_author_idx ON works (author_id, status, published_at DESC);

CREATE TABLE article_stats (
    article_id   text PRIMARY KEY REFERENCES works (id) ON DELETE CASCADE,
    views        bigint NOT NULL DEFAULT 0,
    unique_views bigint NOT NULL DEFAULT 0,
    saved_by     integer NOT NULL DEFAULT 0,
    likes        integer NOT NULL DEFAULT 0
);

-- UV 去重：主键即「同一账号同一天同一作品只计一次」
CREATE TABLE work_view_days (
    work_id    text NOT NULL REFERENCES works (id) ON DELETE CASCADE,
    user_id    text NOT NULL REFERENCES users (id),
    view_day   date NOT NULL,
    counted_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (work_id, user_id, view_day)
);

CREATE TABLE work_likes (
    work_id    text NOT NULL REFERENCES works (id) ON DELETE CASCADE,
    user_id    text NOT NULL REFERENCES users (id),
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (work_id, user_id)
);

CREATE TABLE work_saves (
    work_id    text NOT NULL REFERENCES works (id) ON DELETE CASCADE,
    user_id    text NOT NULL REFERENCES users (id),
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (work_id, user_id)
);

CREATE TABLE comments (
    id                text PRIMARY KEY,
    work_id           text NOT NULL REFERENCES works (id) ON DELETE CASCADE,
    author_id         text NOT NULL REFERENCES users (id),
    parent_id         text REFERENCES comments (id) ON DELETE CASCADE,
    reply_to_user_id  text REFERENCES users (id),
    reply_to_nickname text,
    body              text NOT NULL,
    created_at        timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT comments_body_len_chk CHECK (char_length(body) BETWEEN 1 AND 200)
);
CREATE INDEX comments_work_idx ON comments (work_id, parent_id, created_at);

CREATE TYPE reaction_kind AS ENUM ('feel', 'want', 'pass');

CREATE TABLE reactions (
    user_id    text NOT NULL REFERENCES users (id),
    target_id  text NOT NULL REFERENCES users (id),
    kind       reaction_kind NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, target_id),
    CONSTRAINT reactions_no_self_chk CHECK (user_id <> target_id)
);
CREATE INDEX reactions_target_idx ON reactions (target_id, updated_at DESC);

CREATE TABLE connections (
    user_a     text NOT NULL REFERENCES users (id),
    user_b     text NOT NULL REFERENCES users (id),
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_a, user_b),
    CONSTRAINT connections_order_chk CHECK (user_a < user_b)
);

CREATE TYPE badge_dimension AS ENUM ('views', 'saves');

CREATE TABLE badge_rules (
    id          text PRIMARY KEY,
    name        text NOT NULL,
    description text NOT NULL,
    dimension   badge_dimension NOT NULL,
    threshold   integer NOT NULL CHECK (threshold > 0),
    influence   integer NOT NULL CHECK (influence BETWEEN 0 AND 100),
    created_at  timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE grants (
    id                    text PRIMARY KEY,
    rule_id               text NOT NULL REFERENCES badge_rules (id),
    user_id               text NOT NULL REFERENCES users (id),
    work_id               text NOT NULL REFERENCES works (id),
    snapshot_views        bigint NOT NULL,
    snapshot_unique_views bigint NOT NULL,
    snapshot_saved_by     integer NOT NULL,
    awarded_at            timestamptz NOT NULL DEFAULT now(),
    -- 同一用户 + 同一规则只派发一次（T+1 job 幂等的依据）
    CONSTRAINT grants_dedupe_uq UNIQUE (rule_id, user_id)
);
CREATE INDEX grants_user_idx ON grants (user_id);

CREATE TYPE activity_kind AS ENUM ('article', 'badge');

CREATE TABLE activity_events (
    id       text PRIMARY KEY,
    kind     activity_kind NOT NULL,
    user_id  text NOT NULL REFERENCES users (id),
    work_id  text REFERENCES works (id),
    grant_id text REFERENCES grants (id),
    at       timestamptz NOT NULL,
    CHECK (
        (kind = 'article' AND work_id IS NOT NULL)
        OR (kind = 'badge' AND grant_id IS NOT NULL)
    )
);
CREATE INDEX activity_user_time_idx ON activity_events (user_id, at DESC);

CREATE TABLE session_tokens (
    token_hash   bytea PRIMARY KEY,
    user_id      text NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at   timestamptz NOT NULL DEFAULT now(),
    last_used_at timestamptz NOT NULL DEFAULT now(),
    expires_at   timestamptz NOT NULL
);

-- MVP 单社区（契约 data-model.md: communityId，MVP 单社区）
INSERT INTO communities (id, name) VALUES ('c1', 'Feel 社区');

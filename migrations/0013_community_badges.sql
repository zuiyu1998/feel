-- 0013: 社区自定义等级徽章（D&D 风格 1–20 级）

-- 仅保存自定义名称覆盖；未设置时默认名称为「社区名称 + lv + 等级」，随社区改名自动变化
CREATE TABLE community_badge_levels (
    community_id text NOT NULL REFERENCES communities (id) ON DELETE CASCADE,
    level        smallint NOT NULL CHECK (level BETWEEN 1 AND 20),
    name         text NOT NULL,
    updated_by   text REFERENCES users (id) ON DELETE SET NULL,
    updated_at   timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (community_id, level)
);

-- 每个社区每个成员至多一枚社区等级徽章
CREATE TABLE community_member_badges (
    community_id text NOT NULL REFERENCES communities (id) ON DELETE CASCADE,
    user_id      text NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    level        smallint NOT NULL CHECK (level BETWEEN 1 AND 20),
    awarded_by   text REFERENCES users (id) ON DELETE SET NULL,
    awarded_at   timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (community_id, user_id)
);
CREATE INDEX community_member_badges_level_idx
    ON community_member_badges (community_id, level, awarded_at DESC);
CREATE INDEX community_member_badges_user_idx
    ON community_member_badges (user_id, awarded_at DESC);

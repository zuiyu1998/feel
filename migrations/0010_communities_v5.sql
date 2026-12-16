-- 0010: 社区维度 v5（多社区资料、成员关系、社区角色）

CREATE TYPE community_status AS ENUM ('active', 'archived');
CREATE TYPE community_role AS ENUM ('owner', 'admin', 'moderator', 'member');

ALTER TABLE communities
    ADD COLUMN description text NOT NULL DEFAULT '',
    ADD COLUMN avatar_color text NOT NULL DEFAULT '#FDE68A',
    ADD COLUMN rules text NOT NULL DEFAULT '',
    ADD COLUMN status community_status NOT NULL DEFAULT 'active',
    ADD COLUMN updated_at timestamptz NOT NULL DEFAULT now();

UPDATE communities
SET description = 'Feel 社区：记录日常、分享作品与问答。',
    rules = '友善交流，尊重每一位成员。'
WHERE id = 'c1';

CREATE TABLE community_members (
    community_id text NOT NULL REFERENCES communities (id) ON DELETE CASCADE,
    user_id      text NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    role         community_role NOT NULL DEFAULT 'member',
    joined_at    timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (community_id, user_id)
);

CREATE INDEX community_members_user_idx
    ON community_members (user_id, joined_at DESC);
CREATE INDEX community_members_community_idx
    ON community_members (community_id, role, joined_at DESC, user_id DESC);
-- 每个社区至多一个 owner（应用层保证不降级/不替换 owner，除转让）
CREATE UNIQUE INDEX community_members_one_owner_uidx
    ON community_members (community_id) WHERE role = 'owner';

-- 回填现有用户到其主社区（成员），每个社区最早加入的用户作为 owner
INSERT INTO community_members (community_id, user_id, role, joined_at)
SELECT community_id, id, 'member', created_at
FROM users
WHERE deleted_at IS NULL;

WITH first_member AS (
    SELECT DISTINCT ON (community_id) community_id, user_id
    FROM community_members
    ORDER BY community_id, joined_at, user_id
)
UPDATE community_members m
SET role = 'owner'
FROM first_member f
WHERE m.community_id = f.community_id AND m.user_id = f.user_id;

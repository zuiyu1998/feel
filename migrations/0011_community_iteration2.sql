-- 0011: 社区迭代 2（社区名称唯一、公告、置顶/精选、举报按社区）

CREATE UNIQUE INDEX communities_name_uidx ON communities (lower(name));

CREATE TYPE pin_kind AS ENUM ('pin', 'feature');

CREATE TABLE community_announcements (
    id           text PRIMARY KEY,
    community_id text NOT NULL REFERENCES communities (id) ON DELETE CASCADE,
    author_id    text NOT NULL REFERENCES users (id),
    title        text NOT NULL,
    body         text NOT NULL DEFAULT '',
    pinned       boolean NOT NULL DEFAULT false,
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX community_announcements_idx
    ON community_announcements (community_id, created_at DESC, id DESC);

CREATE TABLE community_pins (
    community_id text NOT NULL REFERENCES communities (id) ON DELETE CASCADE,
    work_id      text NOT NULL REFERENCES works (id) ON DELETE CASCADE,
    kind         pin_kind NOT NULL,
    pinned_by    text NOT NULL REFERENCES users (id),
    pinned_at    timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (community_id, work_id, kind)
);
CREATE INDEX community_pins_idx
    ON community_pins (community_id, kind, pinned_at DESC, work_id DESC);

-- 举报归属社区：从目标作品/评论所属作品反查；无法推导时回落默认社区 c1
ALTER TABLE reports ADD COLUMN community_id text REFERENCES communities (id);

UPDATE reports r
SET community_id = w.community_id
FROM works w
WHERE r.community_id IS NULL
  AND (
      (r.target_type = 'work' AND w.id = r.target_id)
      OR (r.target_type = 'comment' AND w.id = (
          SELECT c.work_id FROM comments c WHERE c.id = r.target_id
      ))
  );

UPDATE reports SET community_id = 'c1' WHERE community_id IS NULL;

ALTER TABLE reports ALTER COLUMN community_id SET NOT NULL;
CREATE INDEX reports_community_idx
    ON reports (community_id, status, created_at DESC, id DESC);

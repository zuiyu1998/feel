-- 0002: 评论点赞/编辑、作品软删除、举报

ALTER TABLE works ADD COLUMN deleted_at timestamptz;
CREATE INDEX works_visible_idx ON works (published_at DESC) WHERE deleted_at IS NULL;

ALTER TABLE comments ADD COLUMN likes integer NOT NULL DEFAULT 0;
ALTER TABLE comments ADD COLUMN edited_at timestamptz;

CREATE TABLE comment_likes (
    comment_id text NOT NULL REFERENCES comments (id) ON DELETE CASCADE,
    user_id    text NOT NULL REFERENCES users (id),
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (comment_id, user_id)
);

CREATE TYPE report_status AS ENUM ('pending', 'resolved', 'dismissed');

CREATE TABLE reports (
    id           text PRIMARY KEY,
    reporter_id  text NOT NULL REFERENCES users (id),
    target_type  text NOT NULL CHECK (target_type IN ('comment')),
    target_id    text NOT NULL,
    reason       text NOT NULL CHECK (char_length(reason) BETWEEN 1 AND 200),
    status       report_status NOT NULL DEFAULT 'pending',
    created_at   timestamptz NOT NULL DEFAULT now(),
    reviewed_at  timestamptz,
    note         text,
    CHECK (
        (status = 'pending' AND reviewed_at IS NULL)
        OR (status <> 'pending' AND reviewed_at IS NOT NULL)
    )
);

-- 同一用户对同一目标只能有一条待处理举报
CREATE UNIQUE INDEX reports_one_pending_uq
    ON reports (reporter_id, target_type, target_id)
    WHERE status = 'pending';
CREATE INDEX reports_status_idx ON reports (status, created_at DESC, id DESC);

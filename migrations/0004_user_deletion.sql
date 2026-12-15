-- 0004: 用户注销（软删除）

ALTER TABLE users ADD COLUMN deleted_at timestamptz;

-- 只索引活跃用户，列表查询都带 deleted_at IS NULL
CREATE INDEX users_active_idx ON users (community_id, last_active_at DESC)
    WHERE deleted_at IS NULL;

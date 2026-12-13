-- 0003: 用户角色 + 作品举报

CREATE TYPE user_role AS ENUM ('member', 'moderator', 'operator');

ALTER TABLE users ADD COLUMN role user_role NOT NULL DEFAULT 'member';

ALTER TABLE reports DROP CONSTRAINT reports_target_type_check;
ALTER TABLE reports
    ADD CONSTRAINT reports_target_type_check CHECK (target_type IN ('comment', 'work'));

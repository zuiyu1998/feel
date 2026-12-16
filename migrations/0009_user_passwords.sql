-- 0009: 用户密码哈希（Argon2id PHC 字符串）
-- NULL 表示旧的无密码账号：登录会返回 401 invalid_credentials，需重新注册获得密码

ALTER TABLE users ADD COLUMN password_hash text;

# Feel 服务端工程设计

> **状态：草案（待评审）** ｜ 最后更新：2026-12-12
> **契约基线**：`feel-contracts` v1.0.0（commit `5da3961`），来源 [../feel-contracts/](../feel-contracts/)
> 本文是工程实现设计：契约里「必须一致」的规则在此给出落地方式，产品理由不重复。契约变更时同步更新本文对应章节。

## 1. 目标与范围

### 1.1 目标

用 Rust 实现 [openapi.yaml](../feel-contracts/openapi.yaml) 描述的 Feel API（23 个路径 / 25 个操作、17 个 schema），行为与前端 mock 参考实现一致，能通过「同一请求对比 mock 与后端响应」的契约测试。

### 1.2 范围

| 范围 | 内容 |
| --- | --- |
| 包含 | 会话 / 登录登出、社区成员与代表作、推荐、作品详情与统计、UV 去重、收藏与点赞、两级评论、第一印象、三档反馈与连接、徽章与 T+1 派发、动态、开发演示接口、种子数据 |
| 不包含 | 内容编辑器与发布后台、私信（D-29）、人的发现流（D-32）、徽章隐藏/排序（D-33/v14）、举报审核、`moderator` 后台（v2）、真实短信（v1.1）、图片/视频上传与播放、分页 |

### 1.3 与契约的关系

契约是事实来源，本文是实现说明。冲突时以契约 + `business-rules.md` 为准，并回写本文与契约（流程见 [README §4](../feel-contracts/README.md)）。本文发现的契约缺口集中在 §12。

## 2. 架构

### 2.1 上下文

```
         ┌───────────────┐        HTTPS/JSON          ┌──────────────────────┐
  Web / 小程序 / App ──────┼──────────────────────────►│  feel-api (Rust)     │
         └───────────────┘   Authorization: Bearer    │  axum + tokio        │
                                                       │  ├─ HTTP 层          │
                                                       │  ├─ 领域服务          │
                                                       │  ├─ 数据访问 (sqlx)   │
                                                       │  └─ 后台任务          │
                                                       └──────────┬───────────┘
                                                                  │ SQL (PostgreSQL)
                                                       ┌──────────▼───────────┐
                                                       │  PostgreSQL 16       │
                                                       └──────────────────────┘
```

v1 的流量与数据量都很小（单社区、动态 30 条、推荐 20 条、评论全量），因此**不引入缓存、消息队列与读写分离**；T+1 派发用进程内定时任务实现，部署单实例。

### 2.2 部署形态

模块化单体（modular monolith）：一个可执行文件、一个数据库 schema、按领域分模块，模块之间只通过领域服务函数与共享类型交互，不跨模块直接写对方的表。

```
feel-api          # HTTP 服务 + 进程内定时任务（单实例）
feel-migrate      # sqlx-cli 迁移（可复用同一 binary 的 migrate 子命令）
```

### 2.3 技术选型

| 关注点 | 选择 | 理由 |
| --- | --- | --- |
| 语言 / 版本 | Rust 2024 edition | 仓库既有配置（`Cargo.toml`） |
| HTTP | `axum` 0.8 | 与 tokio/tower 生态一致，提取器适合做鉴权与分页 |
| 运行时 | `tokio`（multi-thread） | 标准选择 |
| 数据库 | PostgreSQL 16 + `sqlx`（编译期校验） | 需要 `unique` / `partial index` / `ON CONFLICT` / `jsonb`；sqlx 的编译期查询检查减少 SQL 拼错 |
| 迁移 | `sqlx migrate`（`migrations/*.sql`） | 与 sqlx 同源，CI 可用 `sqlx migrate run --dry-run` |
| 序列化 | `serde` + `time` | 契约要求 ISO-8601 UTC，字段命名用 `#[serde(rename_all = "camelCase")]` |
| 错误 | `thiserror` + 自定义 `IntoResponse` | 统一 `{ code, message }` |
| 校验 | 手写校验（长度/枚举） | 契约校验规则少，避免 `validator` 与错误码映射的间接层 |
| 日志/追踪 | `tracing` + `tracing-subscriber`（JSON） | 请求 ID、SQL 慢查询 |
| 配置 | `figment` 或 `serde` + env | 12-factor，环境变量覆盖 |
| OpenAPI | **以契约文件为准，不代码生成** | 从 `openapi.yaml` 生成 Rust 类型无法表达错误码语义与业务排序；反过来用契约测试校验实现 |
| 契约测试 | `schemathesis` 对运行中的服务跑 `openapi.yaml` | 覆盖状态码、schema、错误体 |

### 2.4 模块划分

| 模块 | 职责 | 主要端点 |
| --- | --- | --- |
| `api` | 路由、提取器（`AuthUser` / `MaybeUser`）、统一错误 → 响应、请求 ID | — |
| `auth` | 登录、登出、会话、token 签发与校验、认证中间件 | `/session`、`/auth/*` |
| `users` | 资料读写、昵称唯一性与 30 天限制、我的主页 | `/me`、`/me/badges`、`PATCH /me`、`GET /me` |
| `community` | 成员、代表作、推荐 | `/community/*` |
| `works` | 作品读取、统计、UV、收藏、点赞 | `/works/{id}`、`/views`、`/save`、`/like`、`/me/works` |
| `comments` | 两级评论、删除级联、计数 | `/works/{id}/comments`、`/comments/{id}` |
| `reactions` | 三档反馈、连接判定 | `/users/{id}`、`/users/{id}/reactions` |
| `badges` | 规则、派发、快照、详情 | `/badges/{grantId}`、`/me/badges` |
| `activity` | 动态事件生成与聚合查询 | `/activity` |
| `dev` | 演示接口（feature gate） | `/dev/*` |
| `jobs` | T+1 徽章派发、计数核对 | 无 HTTP |

### 2.5 建议目录结构

```
src/
├── main.rs            # 启动：配置、连接池、迁移检查、路由、定时任务
├── lib.rs
├── config.rs
├── error.rs           # ApiError + code 映射
├── db.rs              # PgPool、事务辅助
├── api/
│   ├── mod.rs         # Router 组装
│   ├── extract.rs     # AuthUser / MaybeUser
│   ├── dto.rs         # 与 openapi schema 一一对应的请求/响应类型
│   └── error.rs       # IntoResponse
├── auth/ users/ community/ works/ comments/ reactions/ badges/ activity/ dev/
│   └── {mod, model, service, handler}.rs
├── jobs/
│   ├── badge_dispatch.rs
│   └── reconcile_stats.rs
└── seed.rs            # /dev/reset 与测试共用种子数据
migrations/
├── 202612120001_init.sql
└── ...
```

## 3. 数据模型

字段类型与 [data-model.md](../feel-contracts/data-model.md) 对齐；下表只补充实现细节（主键、唯一约束、索引、级联）。

### 3.1 实体关系（实现视角）

```
communities 1 ─ N users 1 ─ N works 1 ─ 1 article_stats
                              │
                              ├─ N comments（parent_id 自引用，深度 ≤ 2）
                              ├─ N work_likes
                              ├─ N work_saves
                              └─ N work_view_days（UV 去重）
users 1 ─ 1 user_identities（手机号 → 用户，登录用）
users 1 ─ N reactions（target 为 users）
users N ─ N users（connections，规范化 a < b）
users 1 ─ N grants ─ 1 badge_rules
works 1 ─ N grants（证据作品）
users 1 ─ N activity_events
```

### 3.2 表设计

```sql
CREATE TYPE community_status AS ENUM ('active', 'archived');
CREATE TYPE community_role AS ENUM ('owner', 'admin', 'moderator', 'member');

CREATE TABLE communities (
    id           text PRIMARY KEY,
    name         text NOT NULL,
    description  text NOT NULL DEFAULT '',
    avatar_color text NOT NULL DEFAULT '#FDE68A',
    rules        text NOT NULL DEFAULT '',
    status       community_status NOT NULL DEFAULT 'active',
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE users (
    id                  text PRIMARY KEY,                    -- u1, u2 ...
    nickname            text NOT NULL,
    initial             text NOT NULL,                       -- 首字/首字母
    avatar_color        text NOT NULL,                       -- 8 个系统色之一
    community_id        text NOT NULL REFERENCES communities(id),
    last_active_at      timestamptz NOT NULL DEFAULT now(),
    comment_count       integer NOT NULL DEFAULT 0,
    replies_received    integer NOT NULL DEFAULT 0,
    nickname_changed_at timestamptz,                          -- NULL = 从未改名
    role                user_role NOT NULL DEFAULT 'member',   -- v4：member / moderator / operator
    deleted_at          timestamptz,                           -- v4.2：注销后软删除
    password_hash       text,                                  -- v4.8：Argon2id PHC 哈希；NULL=旧无密码账号
    created_at          timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX users_nickname_uidx ON users (lower(nickname));

-- 社区成员关系与社区级角色（v5.0）；每社区至多一个 owner
CREATE TABLE community_members (
    community_id text NOT NULL REFERENCES communities (id) ON DELETE CASCADE,
    user_id      text NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    role         community_role NOT NULL DEFAULT 'member',
    joined_at    timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (community_id, user_id)
);
CREATE UNIQUE INDEX community_members_one_owner_uidx
    ON community_members (community_id) WHERE role = 'owner';
CREATE INDEX community_members_user_idx ON community_members (user_id, joined_at DESC);
CREATE INDEX community_members_community_idx
    ON community_members (community_id, role, joined_at DESC, user_id DESC);

-- v5.1：社区名称唯一（大小写不敏感）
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

-- v5.2：封禁 / 禁言（banned=true 表示封禁；muted_until 未来时间表示禁言）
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
CREATE INDEX community_bans_active_idx ON community_bans (community_id, banned);

-- v5.6：社区自定义等级徽章（D&D 风格 1–20 级）
-- 仅保存自定义名称覆盖；未自定义时名称实时计算为「社区名称 + lv + 等级」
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

-- v5.7：社区贡献经验流水与成员经验/等级（D&D 5e 1–20 级阈值）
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

-- v5.1：举报归属社区（从目标作品/评论所属作品回填；无法推导回落 c1）
ALTER TABLE reports ADD COLUMN community_id text REFERENCES communities (id);
CREATE INDEX reports_community_idx
    ON reports (community_id, status, created_at DESC, id DESC);
CREATE INDEX users_members_idx ON users (community_id, last_active_at DESC);

-- 登录身份：契约不暴露手机号，单独成表；一个用户一个手机号（v1）
CREATE TABLE user_identities (
    user_id    text PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    phone      text NOT NULL UNIQUE,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TYPE work_kind   AS ENUM ('article', 'video');
CREATE TYPE work_status AS ENUM ('draft', 'published');

CREATE TABLE works (
    id               text PRIMARY KEY,                        -- a1 / v1 ...
    author_id        text NOT NULL REFERENCES users(id),
    community_id     text NOT NULL REFERENCES communities(id),
    title            text NOT NULL,
    body             text NOT NULL DEFAULT '',
    kind             work_kind NOT NULL,
    status           work_status NOT NULL DEFAULT 'draft',
    cover_color      text NOT NULL,
    cover_url        text,
    published_at     timestamptz,                             -- published 时必填
    updated_at       timestamptz NOT NULL DEFAULT now(),
    created_at       timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT works_published_at_chk
        CHECK (status <> 'published' OR published_at IS NOT NULL),
    CONSTRAINT works_id_kind_key UNIQUE (id, kind)
);
CREATE INDEX works_community_idx ON works (community_id, status, published_at DESC);
CREATE INDEX works_author_idx    ON works (author_id, status, published_at DESC);

-- 方案 B（迁移 0008）：类型专属字段放扩展表，(work_id, kind) 复合外键保证与 works.kind 一致
CREATE TABLE work_videos (
    work_id          text PRIMARY KEY REFERENCES works(id) ON DELETE CASCADE,
    kind             work_kind NOT NULL DEFAULT 'video' CHECK (kind = 'video'),
    duration_seconds integer NOT NULL CHECK (duration_seconds > 0),
    CONSTRAINT work_videos_kind_match FOREIGN KEY (work_id, kind) REFERENCES works(id, kind)
);

CREATE TABLE work_answers (
    work_id       text PRIMARY KEY REFERENCES works(id) ON DELETE CASCADE,
    kind          work_kind NOT NULL DEFAULT 'answer' CHECK (kind = 'answer'),
    question_id   text NOT NULL,
    question_kind work_kind NOT NULL DEFAULT 'question' CHECK (question_kind = 'question'),
    CONSTRAINT work_answers_kind_match FOREIGN KEY (work_id, kind) REFERENCES works(id, kind),
    CONSTRAINT work_answers_question_match
        FOREIGN KEY (question_id, question_kind) REFERENCES works(id, kind)
);
CREATE INDEX work_answers_question_idx ON work_answers (question_id);

CREATE TABLE article_stats (
    article_id   text PRIMARY KEY REFERENCES works(id) ON DELETE CASCADE,
    views        bigint NOT NULL DEFAULT 0,
    unique_views bigint NOT NULL DEFAULT 0,
    saved_by     integer NOT NULL DEFAULT 0,
    likes        integer NOT NULL DEFAULT 0
);

-- UV 去重：唯一约束即规则「同账号同天只计一次」
CREATE TABLE work_view_days (
    work_id    text NOT NULL REFERENCES works(id) ON DELETE CASCADE,
    user_id    text NOT NULL REFERENCES users(id),
    view_day   date NOT NULL,                                 -- 见 §5.2 时区约定
    counted_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (work_id, user_id, view_day)
);

CREATE TABLE work_likes (
    work_id    text NOT NULL REFERENCES works(id) ON DELETE CASCADE,
    user_id    text NOT NULL REFERENCES users(id),
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (work_id, user_id)
);

CREATE TABLE work_saves (
    work_id    text NOT NULL REFERENCES works(id) ON DELETE CASCADE,
    user_id    text NOT NULL REFERENCES users(id),
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (work_id, user_id)
);

CREATE TABLE comments (
    id                text PRIMARY KEY,                       -- c1 ...
    work_id           text NOT NULL REFERENCES works(id) ON DELETE CASCADE,
    author_id         text NOT NULL REFERENCES users(id),
    parent_id         text REFERENCES comments(id) ON DELETE CASCADE, -- 一级为 NULL
    reply_to_user_id  text REFERENCES users(id),
    reply_to_nickname text,
    body              text NOT NULL,
    created_at        timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT comments_body_len_chk CHECK (char_length(body) BETWEEN 1 AND 200)
);
CREATE INDEX comments_work_idx ON comments (work_id, parent_id, created_at);

CREATE TYPE reaction_kind AS ENUM ('feel', 'want', 'pass');

CREATE TABLE reactions (
    user_id    text NOT NULL REFERENCES users(id),
    target_id  text NOT NULL REFERENCES users(id),
    kind       reaction_kind NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, target_id),
    CONSTRAINT reactions_no_self_chk CHECK (user_id <> target_id)
);
CREATE INDEX reactions_target_idx ON reactions (target_id, updated_at DESC);

CREATE TABLE connections (
    user_a     text NOT NULL REFERENCES users(id),
    user_b     text NOT NULL REFERENCES users(id),             -- 约定 user_a < user_b
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (user_a, user_b),
    CONSTRAINT connections_order_chk CHECK (user_a < user_b)
);

CREATE TYPE badge_dimension AS ENUM ('views', 'saves');

CREATE TABLE badge_rules (
    id          text PRIMARY KEY,                              -- rule-*
    name        text NOT NULL,
    description text NOT NULL,
    dimension   badge_dimension NOT NULL,
    threshold   integer NOT NULL CHECK (threshold > 0),
    influence   integer NOT NULL CHECK (influence BETWEEN 0 AND 100),
    created_at  timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE grants (
    id                    text PRIMARY KEY,                    -- grant-*
    rule_id               text NOT NULL REFERENCES badge_rules(id),
    user_id               text NOT NULL REFERENCES users(id),
    work_id               text NOT NULL REFERENCES works(id),  -- 证据作品
    snapshot_views        bigint NOT NULL,
    snapshot_unique_views bigint NOT NULL,
    snapshot_saved_by     integer NOT NULL,
    awarded_at            timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT grants_dedupe_uq UNIQUE (rule_id, user_id)      -- 同用户同规则只派发一次
);
CREATE INDEX grants_user_idx ON grants (user_id);

CREATE TYPE activity_kind AS ENUM ('article', 'badge');

CREATE TABLE activity_events (
    id       text PRIMARY KEY,
    kind     activity_kind NOT NULL,
    user_id  text NOT NULL REFERENCES users(id),               -- 事件主体（作品作者 / 获章者）
    work_id  text REFERENCES works(id),
    grant_id text REFERENCES grants(id),
    at       timestamptz NOT NULL,
    CHECK ((kind = 'article' AND work_id IS NOT NULL) OR
           (kind = 'badge'   AND grant_id IS NOT NULL))
);
CREATE INDEX activity_user_time_idx ON activity_events (user_id, at DESC);

CREATE TABLE media (
    id         text PRIMARY KEY,
    owner_id   text NOT NULL REFERENCES users(id),
    file_name  text NOT NULL,
    mime       text NOT NULL,
    size_bytes bigint NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE session_tokens (
    token_hash   bytea PRIMARY KEY,                            -- sha256(token)
    user_id      text NOT NULL REFERENCES users(id),
    created_at   timestamptz NOT NULL DEFAULT now(),
    last_used_at timestamptz NOT NULL DEFAULT now(),
    expires_at   timestamptz NOT NULL
);
```

### 3.3 不变量落地

| 契约不变量 | 实现手段 |
| --- | --- |
| 徽章只由已发布作品产生 | 派发 job 只扫描 `status = 'published'`；`grants.work_id` 外键指向作品 |
| 第一印象 = 影响力降序前 20，不可隐藏 | `GET /users/{id}` 查询 `ORDER BY influence DESC LIMIT 20`；无隐藏/排序列，无相关端点 |
| UV 同账号同天只计一次 | `work_view_days` 主键 + `ON CONFLICT DO NOTHING`，仅插入成功时 `unique_views += 1` |
| 评论深度 ≤ 2 | 写入时把 `parentId` 归一化为根评论（§5.4）；DB 侧只允许 `parent_id` 指向一级评论（服务层校验，`CHECK` 无法表达） |
| 删除一级评论级联删回复 | `comments.parent_id ... ON DELETE CASCADE` |
| 昵称全局唯一 | `users_nickname_uidx`（`lower(nickname)`，忽略大小写）→ 冲突映射 `409 nickname_taken` |
| 30 天限改一次 | 条件更新：`WHERE nickname_changed_at IS NULL OR nickname_changed_at < now() - interval '30 days'`，`rows_affected = 0` 时区分「被占用」与「被锁定」 |
| 快照不可篡改 | 无 `UPDATE grants SET snapshot_*` 路径；只读代码路径 + 可选触发器拒绝更新该三列 |
| 连接对称 | `connections` 规范化存储（`user_a < user_b`） |

## 4. API 层设计

### 4.1 通用约定

| 项 | 实现 |
| --- | --- |
| 前缀 | 路由统一挂在 `/api/v1` |
| 内容类型 | `application/json; charset=utf-8`；错误体固定 `{ code, message }` |
| 时间 | 内部用 `time::OffsetDateTime`，序列化为 UTC ISO-8601（毫秒精度以贴近契约示例） |
| ID | 契约示例为 `u1` / `a1` / `c1` / `grant-*`；实现用前缀 + UUIDv7（`u_` / `w_` / `c_` / `grant_`）或开发种子固定短 ID，**不依赖 ID 格式** |
| 空值 | `Option<T>` + `nullable: true`；`Session.user` 未登录时为 `null` |
| 列表 | 业务排序 + 上限；v1 无分页参数，`limit` 由服务端常量控制 |
| 鉴权失败 | `401 {"code":"unauthorized"}`（见 §7） |

### 4.2 端点映射

HTTP 方法 / 路径 → 模块 → 权限（guest 可读 / member 才能写）→ 副作用。响应 schema 以契约 `$ref` 为准。

| 端点 | 模块 | 权限 | 关键逻辑 |
| --- | --- | --- | --- |
| `GET /session` | auth | guest | `signedIn` + 用户；无 token 返回 `{signedIn:false,user:null}` |
| `POST /auth/register` | auth | guest | 手机号 + 昵称 + 密码（8–64 字）注册，成功后自动登录；`409 phone_exists` / `409 nickname_taken`；密码哈希存 `users.password_hash`（v4.8） |
| `POST /auth/login` | auth | guest | 已注册手机号 + 密码；错误密码 `401 invalid_credentials`，未注册 `404 account_not_found`；响应带 `token`（G-14） |
| `POST /auth/password/reset` | auth | guest | 重置密码：手机号 + 验证码 + 新密码，撤销全部会话；验证码错 `401 invalid_code`、未注册 `404 account_not_found`（v4.9） |
| `PATCH /me/password` | auth | member | 修改密码：校验当前密码 + 新密码 8–64 字，保留当前 token 并撤销其他会话（v4.9） |
| `POST /auth/logout` | auth | member | 删除/失效当前 token → `204` |
| `POST /auth/refresh` | auth | member | 轮换 token：旧 token 立即失效，返回新 `Session`（v4.1） |
| `GET /me` | users | member | 资料 + `preview` + `wall` + `stats`（A-02） |
| `PATCH /me` | users | member | 昵称 2–20、唯一、30 天；`avatarColor` 白名单 → `200 User` |
| `GET /me/works` | works | member | `WorkSummary[]`，支持 `status` 与 keyset 分页（v2/v1.3） |
| `GET /me/badges` | badges | member | `influence DESC LIMIT 20` |
| `GET /discover/communities` | communities | guest | 社区发现/推荐页：活跃社区按热度分 `成员×2 + 作品×3 + 7 日新增成员×5 + 7 日新增作品×4` 排序，`?limit=` 默认 10 最多 50；返回 `CommunityRecommendation[]`（v5.4） |
| `GET /communities` | communities | guest | 公开活跃社区列表：创建时间倒序，`?q=` 名称搜索 + keyset 分页（v5.1） |
| `POST /communities` | communities | member | 创建社区（创建者 owner 并加入）；重名 409、创建数超 `MAX_COMMUNITIES_PER_USER` 409（v5.1） |
| `GET /communities/{id}` | communities | guest | 社区详情：资料 + 成员数 + 已发布内容数 + `joined`/`myRole` + `latestAnnouncement`（v5.0/v5.1） |
| `PATCH /communities/{id}` | communities | owner/admin/operator | 编辑名称/简介/头像色/规则；重名 409 `community_name_taken`（v5.1） |
| `GET /communities/{id}/stats` | communities | guest | 社区统计：成员/作品/阅读/收藏/点赞/评论/7 日新增（v5.2） |
| `GET /communities/{id}/leaderboard/members` | communities | guest | 成员贡献排行：`works×10 + 获赞 + 评论`，同分按作品数、用户 id；`?window=all|7d|30d`；含 `xp`/`level`；默认 20 最多 50；`CommunityMemberRanking[]`（v5.4/v5.5/v5.7） |
| `GET /communities/{id}/leaderboard/works` | communities | guest | 作品热度排行：`去重阅读 + 收藏×5 + 点赞×2 + 评论×3`，同分按发布时间倒序、作品 id；`?window=all|7d|30d`；默认 20 最多 50；`CommunityWorkRanking[]`（v5.4/v5.5） |
| `POST /communities/{id}/archive` | communities | owner/admin/operator | 归档社区（status=archived），归档后只读（v5.3） |
| `POST /communities/{id}/unarchive` | communities | owner/admin/operator | 取消归档（status=active）（v5.3） |
| `GET /communities/{id}/members` | communities | guest | `last_active_at DESC, id DESC`，`role` 筛选、`q` 昵称搜索、keyset 分页（v5.0） |
| `POST /communities/{id}/join` | communities | member | 幂等加入（成员），返回 `CommunityMembership`（v5.0） |
| `DELETE /communities/{id}/join` | communities | member | 退出：owner 409 `owner_cannot_leave`；退出主社区切换主社区，否则 409 `home_community_locked`（v5.0） |
| `GET /me/communities` | communities | member | 已加入社区 + 角色 + `joinedAt`（v5.0） |
| `GET /me/community-badges` | communities | member | 我获得的社区等级徽章（社区名、等级、名称、授予时间，倒序）（v5.6） |
| `GET /communities/{id}/badge-levels` | communities | guest | 1–20 级社区徽章配置（默认名=社区名称+lv+等级，`custom` 标记）`CommunityBadgeLevel[]`（v5.6） |
| `PUT /communities/{id}/badge-levels/{level}` | communities | owner/admin/operator | 设置某级自定义名称（1–30 字），标题/名称类校验（v5.6） |
| `DELETE /communities/{id}/badge-levels/{level}` | communities | owner/admin/operator | 重置为默认名称（幂等，返回默认名与 `custom=false`）（v5.6） |
| `PUT /communities/{id}/members/{userId}/badge` | communities | owner/admin/moderator/operator | 授予/调整成员社区徽章（1–20 级；目标须为当前成员；每社区每人一枚）（v5.6） |
| `DELETE /communities/{id}/members/{userId}/badge` | communities | owner/admin/moderator/operator | 撤销成员社区徽章（无徽章 404）（v5.6） |
| `GET /communities/{id}/members/{userId}/xp` | communities | guest | 成员社区贡献经验与等级（无经验返回 0/Lv1/下一级 300/updatedAt null；满级 nextLevelXp=null；非成员 404）（v5.7） |
| `PATCH /communities/{id}/members/{userId}/role` | communities | member/operator | owner/admin 或平台 operator；仅可设 member/moderator/admin；不能改自己/owner（v5.0） |
| `DELETE /communities/{id}/members/{userId}` | communities | owner/admin/operator | 移除成员；不能移除 owner/自己；admin 不能移除 admin；主社区且无其他社区 409 `home_community_locked`（v5.2） |
| `PUT /communities/{id}/owner` | communities | owner/operator | 转让 owner：原 owner 降为 admin，目标成为 owner（v5.2） |
| `POST /communities/{id}/members/{userId}/mute` | communities | owner/admin/moderator/operator | 禁言 1–2592000 秒；moderator 仅可禁言 member，admin 不能禁言 admin；返回 `CommunitySanction`（v5.2） |
| `DELETE /communities/{id}/members/{userId}/mute` | communities | owner/admin/moderator/operator | 解除禁言（v5.2） |
| `POST /communities/{id}/bans` | communities | owner/admin/operator | 封禁成员（移出社区并禁止再加入，主社区无其他社区则 409）；返回 `CommunitySanction`（v5.2） |
| `GET /communities/{id}/bans` | communities | owner/admin/moderator/operator | 封禁/禁言列表（创建时间倒序 keyset 分页）`CommunitySanction[]`（v5.3） |
| `DELETE /communities/{id}/bans/{userId}` | communities | owner/admin/operator | 解除封禁（v5.2） |
| `GET /communities/{id}/works` | communities | guest | 社区作品，`?kind=` 类型筛选、`?feed=latest|pinned|featured`、`?q=` 标题/正文搜索 + keyset 分页；未知社区 404（v5.0/v5.1/v5.3） |
| `GET /communities/{id}/announcements` | communities | guest | 公告列表（创建时间倒序，keyset 分页）（v5.1） |
| `POST /communities/{id}/announcements` | communities | owner/admin/operator | 发布公告（标题 1–100、正文 ≤2000、`pinned`）（v5.1） |
| `PATCH /communities/{id}/announcements/{announcementId}` | communities | owner/admin/operator | 编辑公告（部分字段）（v5.1） |
| `DELETE /communities/{id}/announcements/{announcementId}` | communities | owner/admin/operator | 删除公告（v5.1） |
| `POST /communities/{id}/pins` | communities | owner/admin/operator | 置顶/精选本社区已发布作品（幂等；置顶最多 3 篇，超限 409 `pin_limit_reached`）（v5.1） |
| `DELETE /communities/{id}/pins/{workId}?kind=` | communities | owner/admin/operator | 取消置顶/精选（`kind` 必填）（v5.1） |
| `GET /communities/{id}/works/recommended` | communities | guest | 社区推荐：`unique_views + saved_by*5`，`?limit=` 默认 20 最多 50（v5.0） |
| `GET /community/members` | community | guest | 兼容别名（deprecated）：主社区成员（排除自己，游客默认 c1） |
| `GET /community/works` | community | guest | 兼容别名（deprecated）：主社区已发布作品（WorkSummary，v2） |
| `GET /community/works/recommended` | community | guest | 兼容别名（deprecated）：主社区推荐（WorkSummary 带统计，v2） |
| `GET /works/{id}` | works | guest | 作品 + 作者 + 统计 + 当前用户 `saved/liked` + 社区名；草稿仅作者可见（A-03） |
| `POST /works` | works | member | 创建草稿：标题 1–100、正文 ≤20000、视频需 `durationSeconds`；可选 `communityId`（默认主社区，须为社区成员；响应 403 `not_community_member`/404）（v1.2/v5.0） |
| `PATCH /works/{id}` | works | member | 编辑自己的草稿；已发布 `409 work_locked`；他人 404（v1.2） |
| `POST /works/{id}/publish` | works | member | 发布草稿：置 `published` + `publishedAt`；重复发布 `409 already_published`（v1.2） |
| `POST /works/{id}/views` | works | guest（G-03） | 计 `views`，UV 首日计 `unique_views`，返回 `{counted}` |
| `PUT /works/{id}/save` | works | member | 幂等切换，事务内维护 `saved_by` |
| `PUT /works/{id}/like` | works | member | 幂等切换，维护 `likes`；游客 401 `like_requires_login` |
| `GET /works/{id}/comments` | comments | guest | 一级倒序 + 回复正序，组装 `CommentThread` |
| `POST /works/{id}/comments` | comments | member | 校验 1–200 字、归一化 `parentId`、写 `replyTo*`、计数 |
| `DELETE /comments/{id}` | comments | member | 仅作者；一级评论级联删回复 → `204` |
| `PATCH /comments/{id}` | comments | member | 作者编辑 1–200 字，写 `editedAt`；他人 403（v3） |
| `PUT /comments/{id}/like` | comments | member | 幂等点赞切换，返回 `{liked}`（v3） |
| `POST /comments/{id}/reports` | reports | member | 举报评论，重复 pending → `409 already_reported`（v3） |
| `GET /works/{id}/answers` | works | guest | 问题的已发布回答列表（WorkSummary，keyset 分页；非问题 404，v4.7） |
| `POST /works/{id}/reports` | reports | member | 举报作品（v4） |
| `POST /works/import` | works | member | 上传 Markdown / 纯文本生成草稿，可选封面图（v4.3 / v4.5） |
| `POST /media` | media | member | 上传图片（png/jpeg/webp/gif），返回 `Media`（v4.3） |
| `GET /media/{id}` | media | guest | 公开读取图片，`Cache-Control: immutable`（v4.3） |
| `POST /works/{id}/unpublish` | works | member | published → draft，`publishedAt` 置空；非已发布 `409 not_published`（v3） |
| `DELETE /works/{id}` | works | member | 软删除，之后任何读取 404（v3） |
| `GET /moderation/reports` | reports | 平台 moderator/operator 或社区 owner/admin/moderator | 举报列表（含 `communityId` 与 `target` 目标摘要，`?status=&communityId=&limit=&cursor=`）；社区角色仅可见其管理的社区（v3/v5.1/v5.3） |
| `POST /moderation/reports/{id}/resolve` | reports | 平台 moderator/operator 或社区 owner/admin/moderator | `dismiss` / `delete_comment` / `delete_work`；按举报所属社区鉴权；重复处理 `409 already_resolved`（v3/v4/v5.1） |
| `GET /moderation/users` | moderation | operator | 用户列表，`?role=&limit=&cursor=`（v4.6） |
| `PATCH /moderation/users/{id}/role` | moderation | operator | 修改角色，不能改自己（v4） |
| `GET /users/{id}` | reactions | guest | 前 20 徽章 + `totalBadges` + `connected` + `alreadyReacted` |
| `POST /users/{id}/reactions` | reactions | member | upsert 三档；双向 feel/want 时写连接，返回 `{connected}` |
| `GET /badges/{grantId}` | badges | guest | grant + rule + 证据作品 + 快照 |
| `GET /activity` | activity | member | 相关人集合 → 事件倒序 `LIMIT 30`；`?communityId=` 按社区过滤（作品事件按作品社区，徽章事件按关联作品社区）（v5.2） |
| `POST /dev/simulate-reads` | dev | dev only | 直接加 `unique_views`，返回最新值 |
| `POST /dev/advance-day` | dev | dev only | 触发同一派发 job，返回 `{granted}` |
| `POST /dev/reset` | dev | dev only | 清库 + 重灌种子 → `204` |
| `POST /dev/switch-user` | dev | dev only | 切换当前会话用户（签发其 token） |

### 4.3 错误映射

| code | HTTP | 触发点 |
| --- | --- | --- |
| `unauthorized` | 401 | 写操作缺少/失效 token |
| `like_requires_login` | 401 | 游客点赞（契约特例，先于通用 401） |
| `invalid_phone` | 400 | `POST /auth/login` 手机号不匹配 `^1\d{10}$` |
| `invalid_password` | 400 | `POST /auth/register` 密码不在 8–64 字符内（v4.8） |
| `invalid_credentials` | 401 | `POST /auth/login` 密码错误或旧账号无 `password_hash`（v4.8） |
| `invalid_code` | 401 | `POST /auth/password/reset` 验证码错误（v4.9） |
| `invalid_current_password` | 400 | `PATCH /me/password` 当前密码不正确（v4.9） |
| `not_community_member` | 403 | 发帖/导入到未加入的社区（v5.0） |
| `owner_cannot_leave` | 409 | 社区 owner 直接退出社区（v5.0） |
| `home_community_locked` | 409 | 退出主社区且没有其他已加入社区（v5.0） |
| `community_name_taken` | 409 | 创建/改名时社区名称已被占用（大小写不敏感唯一）（v5.1） |
| `community_limit_reached` | 409 | 用户拥有的社区数已达 `MAX_COMMUNITIES_PER_USER`（v5.1） |
| `pin_limit_reached` | 409 | 社区置顶作品已达 3 篇上限（v5.1） |
| `community_banned` | 403 | 用户已被该社区封禁：重新加入/发帖/导入/评论（v5.2） |
| `community_muted` | 403 | 用户在该社区被禁言：发帖/导入/评论（v5.2） |
| `community_archived` | 403 | 社区已归档（只读）：加入/发帖/导入/评论/发布（v5.3） |
| `nickname_taken` | 409 | `PATCH /me` 唯一索引冲突 |
| `nickname_locked` | 409 | `PATCH /me` 距 `nickname_changed_at` < 30 天 |
| `not_found` | 404 | 作品 / 评论 / 徽章 / 用户不存在（含草稿对他人的 404） |
| `forbidden` | 403 | 删除他人评论 |
| `comment_empty` | 400 | 正文 trim 后为空 |
| `comment_too_long` | 400 | 正文 > 200 字（按 Unicode 字符计，G-13） |
| `internal` | 500 | 未预期错误，日志记录 `trace_id`，响应不泄露细节 |

实现上 `ApiError` 枚举承载 `(StatusCode, &'static str code, String message)`，`IntoResponse` 统一输出。

## 5. 关键逻辑

### 5.1 认证与会话

1. `POST /auth/register`（契约 v4.8）：校验手机号格式、昵称（原样 2–20 字，控制字符替换为空格）与密码（8–64 字）→ 手机号 / 昵称唯一性（`409 phone_exists` / `409 nickname_taken`）→ 用 Argon2id 生成 PHC 哈希（含随机盐，明文不落库、不写日志）→ 建用户（`nicknameChangedAt = now()`，即注册即占用 30 天改名额度）→ 签发 token → `201 Session`。
   `POST /auth/login`：只接受已注册手机号（未注册 `404 account_not_found`）；按 `users.password_hash` 校验密码（错误或为空 `401 invalid_credentials`）；校验通过后签发 token，其余同下。
   密码哈希：release 用 Argon2 默认参数（Argon2id，19 MiB / 2 轮）；debug/test 构建用低成本参数加快测试；校验时参数取自存储的 PHC 字符串。
   演示账号：种子用户 u1–u4（手机号 13800000001–13800000004）统一密码 `feel-demo-123456`（`seed::DEMO_PASSWORD`），仅开发演示用。
   历史说明：v1–v4.3 采用「登录自动建号 + 固定验证码」，v4.4 起改为开放注册，v4.8 起改为密码注册/登录。
2. 提取器 `MaybeUser`：读 `Authorization: Bearer`，查 `session_tokens`（`token_hash`，校验 `expires_at`），更新 `last_used_at`，注入 `CurrentUser`；`AuthUser` 在缺失时返回 401。
3. `GET /session`：有有效 token 返回用户，否则 `{signedIn:false, user:null}`。
4. `POST /auth/logout`：删除当前 token 行 → `204`。
5. 过期策略：token 30 天有效；`POST /auth/refresh` 轮换（删除旧 token + 签发新 token，有效期从刷新时刻重新计算，并发刷新只有一个成功）。
6. 写操作前刷新 `users.last_active_at`，保证成员列表按活跃度排序有数据可依。
7. 修改/重置密码（契约 v4.9）：`PATCH /me/password` 校验当前密码（错误 `400 invalid_current_password`）后重新哈希，成功后保留当前 token、撤销该用户其他会话；`POST /auth/password/reset` 用手机号 + 短信验证码（开发 mock 值 `SMS_MOCK_CODE`，默认 `123456`）重置，验证码错误 `401 invalid_code`、未注册 `404 account_not_found`，成功后撤销全部会话。新密码规则与注册一致（8–64 字）。

### 5.2 UV 与阅读（D-01）

契约没有停留时长字段，D-01「停留 ≥ 10s」由客户端在上报前判定，服务端不可验证（G-11）。服务端规则：

```
POST /works/{id}/views（member 或游客，见 G-03）
BEGIN;
UPDATE article_stats SET views = views + 1 WHERE article_id = $id;
INSERT INTO work_view_days (work_id, user_id, view_day)
     VALUES ($id, $uid, $day)
ON CONFLICT (work_id, user_id, view_day) DO NOTHING;
若插入 1 行:  UPDATE article_stats SET unique_views = unique_views + 1 ...;
COMMIT;
返回 { counted: 是否首次(账号, 作品, 天) };
```

- `view_day` 的日界：按配置的 `UV_DAY_TZ`（默认 UTC，可设 `+08:00` 等固定偏移）归日；契约 v1.3 已注明该语义（G-12 已解决）。
- 总阅读 `views` 每次调用 +1（含同日重复），与「总阅读 / 去重阅读」口径一致。
- 作品必须为 `published`，否则 404。

### 5.3 收藏与点赞

`PUT` 语义为**幂等切换**（有则删、无则加），返回最新状态与更新后的计数：

```
BEGIN;
SELECT 1 FROM work_likes WHERE work_id=$id AND user_id=$uid FOR UPDATE;  -- 行锁避免并发丢失
DELETE / INSERT ...
UPDATE article_stats SET likes = likes ± 1 WHERE article_id=$id;
COMMIT;
```

计数以 `article_stats` 为准（列表与详情共用），`work_likes` / `work_saves` 明细是事实源；后台 `reconcile_stats` 每日核对一次，发现漂移只记告警不自动改（避免掩盖并发缺陷）。点赞与收藏都**不产生徽章**，不写 `activity_events`。

### 5.4 评论

> v3.0 补充：评论可点赞（`comment_likes` 明细 + `comments.likes` 计数）、作者可编辑（写 `editedAt`）、
> 任何登录用户可举报；编辑不限时间窗（A-07）。举报与审核见 §5.11。

- 发表：`body` 去首尾空白后 1–200 字符（Unicode 标量，与前端 `.length` 差异见 G-13）；`parentId` 为 `null` 时是一级评论；不为空时查父评论——若父评论本身是回复，则**归一化为其根评论**（契约「回复的回复仍挂到一级评论下」），并写入 `reply_to_user_id` / `reply_to_nickname` = 被回复评论作者。
- 删除：仅作者，否则 403；一级评论删除依赖 `ON DELETE CASCADE` 清除回复。
- 计数：新增评论时 `author.comment_count += 1`；新增回复时 `author.comment_count += 1` 且 `root_comment_author.replies_received += 1`（用于成员卡片辅助信息）。
- 排序：一级 `created_at DESC`，回复 `created_at ASC`；全量返回（G-08）。

### 5.5 反馈与连接

- `POST /users/{id}/reactions`：`ON CONFLICT (user_id,target_id) DO UPDATE SET kind = excluded.kind`（可改档，契约未禁止，A-05）。
- 连接判定：`feel|want` 写入后，若反向记录存在且也为 `feel|want`，插入 `connections`（`user_a < user_b` 规范化）；`pass` 不参与，也不解除已建立的连接。
- `GET /users/{id}`：`alreadyReacted` = 我是否对该用户反馈过；`connected` 查 `connections`。游客浏览时两者为 `false`。

### 5.6 排序与列表

| 列表 | SQL 要点 |
| --- | --- |
| 推荐 | `JOIN article_stats ORDER BY unique_views + saved_by*5 DESC, published_at DESC LIMIT 20`；同分用 `published_at`、再以 `id` 保证稳定；固定前 20，不分页 |
| 社区成员 | `ORDER BY last_active_at DESC LIMIT 50`（契约无上限，暂用常量，A-06），排除当前用户 |
| 评论区 | 一次查询取出 `parent_id IS NULL` 的一级评论，再一次查询取回复（`parent_id = ANY(...)`），内存组装，避免 N+1 |
| 动态 | 先算相关人集合（SQL `UNION`：连接 ∪ 我反馈过 ∪ 反馈过我，排除自己），再 `JOIN activity_events ORDER BY at DESC LIMIT 30` |
| 我的徽章 | `JOIN badge_rules ORDER BY influence DESC LIMIT 20` |

### 5.7 徽章 T+1 派发

流程（每天 `BADGE_DISPATCH_AT`，默认 03:00 UTC；`POST /dev/advance-day` 复用同一函数）：

```
1. 取所有已发布作品及其统计 snapshot
2. 对每条 badge_rule 命中判断：
     dimension = views  → stats.unique_views >= threshold
     dimension = saves  → stats.saved_by   >= threshold
   按「用户 + 规则」归并：
     - 同一作品可能命中多条规则；
     - 同一作者同一规则只派发一次（按 rule_id + author_id 去重，取最早达标的作品作为证据）
3. INSERT INTO grants ... ON CONFLICT (rule_id, user_id) DO NOTHING
4. 每个新 grant：写 activity_events(kind='badge')，把 rule 描述与证据作品标题放进查询时的 join
5. 返回本次实际插入行数 granted
```

- **幂等**：`grants_dedupe_uq` + `ON CONFLICT DO NOTHING`，job 可重复执行、可补跑（按天扫描而非「只在当天事件」）。
- **快照**：写入时的 `views / unique_views / saved_by`，后续统计增长不改快照。
- **不派发**：草稿作品、评论/点赞/收藏行为本身（契约 §5）。
- **规则配置**：v1 用种子数据固定若干规则（运营后台在 v2），`influence` 0–100。
- **时区**：聚合窗口按 G-12 的日界约定，先与 UV 统一。

### 5.8 动态

- 作品发布：`works` 置为 `published` 时写 `activity_events(kind='article', at=published_at)`。
- 徽章派发：job 写 `kind='badge'`。
- 读取：`excerpt` = `body` 前 60 字符（换行折叠为空格）；作品事件 join 最新统计；徽章事件 join rule + 证据作品标题。作品在 v1 无删除接口，事件不会出现悬挂引用。
- 只含相关人，不含自己；30 条上限，无分页。


### 5.9 资料编辑

```
PATCH /me { nickname, avatarColor }
1. 校验长度 2–20、颜色在白名单（8 色）
2. UPDATE users
      SET nickname = $n, avatar_color = $c,
          nickname_changed_at = CASE WHEN nickname IS DISTINCT FROM $n
                                     THEN now() ELSE nickname_changed_at END
    WHERE id = $uid
      AND (nickname IS DISTINCT FROM $n
           OR nickname_changed_at IS NULL
           OR nickname_changed_at < now() - interval '30 days')
```

先查重名得到 409，再查锁定得到 409；并发改名靠唯一索引兜底，把唯一冲突映射为 `nickname_taken`。`initial` 在昵称变更时同步重算。

### 5.11 举报与审核（契约 v3.0）

- 举报对象目前只有评论（`target_type = 'comment'`）；同一用户对同一评论只允许一条 `pending` 举报，
  由部分唯一索引兜底，重复提交返回 `409 already_reported`。
- 审核身份基于用户角色（v4）：`moderator` 与 `operator` 都能审核；`operator` 还能改角色。
  角色通过 `PATCH /moderation/users/{id}/role` 管理，运营账号由 `OPERATOR_PHONES` 在登录时提升。
- 处理决定：`dismiss`（忽略，状态 `dismissed`）或 `delete_comment`（删除被举报评论，级联删除回复，
  状态 `resolved`）；处理写入 `reviewedAt` 与可选 `note`，重复处理返回 `409 already_resolved`。
- 运营删除评论会按明细回填评论计数，避免 `commentCount` / `repliesReceived` 漂移。

### 5.14 问答：问题与回答（契约 v4.7）

- 提问与回答与文章/视频同级：`Work.kind` 增加 `question` / `answer`，共用草稿、发布、下架、删除、
  评论、点赞、收藏、举报、审核等全链路。
- `question`：与 `article` 一样是标题 + 正文（96 字符标题 / 20000 正文），不接受 `durationSeconds`。
- `answer`：创建时必须提供 `questionId`，指向**存在且未删除**的 `question` 作品（否则 `400 invalid_request`；
  指向非问题作品同样 400）；非 `answer` 类型不接受 `questionId`。`kind` 创建后不可变，`questionId` 随之为不可变。
- 问题答案列表：`GET /works/{id}/answers` 返回该问题的已发布回答（`WorkSummary`，按发布时间倒序，
  keyset 分页，`cursor` 为回答作品 id）；`id` 不是问题（或不存在/已删除）返回 404；草稿回答不出现在列表。
- 删除问题时，其下所有回答一并软删除（作者删除与审核 `delete_work` 走同一 SQL）；
  问题下架不影响已回答内容的可见性。
- 问答与文章平级出现在社区作品列表 / 推荐 / 我的作品中；现有作品交互接口无需区分 `kind`。

### 5.15 作品存储方案 B：基表 + 类型扩展表（迁移 0008）

- `works` 只保留所有类型公共字段；类型专属字段放扩展表：
  `work_videos(work_id, duration_seconds)`、`work_answers(work_id, question_id)`。
- 扩展表用 `(work_id, kind)` 复合外键引用 `works(id, kind)`，`kind` 列默认且 CHECK 为对应类型——
  「非视频作品却有视频扩展行」「非回答作品却有回答扩展行」在数据库层直接拒绝；
  回答的 `question_id` 另用 `(question_id, question_kind)` 复合外键保证目标必须是 `question`。
- 查询通过 `LEFT JOIN` 拼装原 DTO：`Work` / `WorkSummary` 对外字段（含 `durationSeconds` / `questionId`）不变，契约无需变更。
- 写入：`create_draft` 在事务内同时写基表与扩展行；`update_draft` 仅视频同步 `work_videos`；
  删除问题级联软删除回答改为按扩展表 `question_id` 定位。
- 新增测试 `tests/storage.rs` 验证上述数据库约束。

### 5.16 社区维度（契约 v5.0）

- 数据模型：`communities` 扩展资料（`description/avatar_color/rules/status/updated_at`）；
  `community_members(community_id, user_id, role, joined_at)` 为成员关系事实表，`role`：owner/admin/moderator/member；
  部分唯一索引保证每社区至多一个 owner。`users.community_id` 保留为「主社区/默认发帖社区」；
  `works.community_id` 为作品归属社区。
- 成员：`POST /communities/{id}/join` 幂等；`DELETE .../join` 退出，owner 不能直接退出（409）；
  退出主社区时把 `users.community_id` 切到其他已加入社区（最早加入），没有其他社区则 409 `home_community_locked`（事务回滚）。新用户注册自动加入默认主社区 `c1`。
- 发帖归属：`POST /works`、`POST /works/import` 可选 `communityId`，缺省为作者主社区；
  必须先通过 `communities::ensure_member`（社区不存在 404，不是成员 403 `not_community_member`，否则 400 `invalid_request`）。
  回答另要求问题与回答同社区（否则 400）。
- 角色管理：`PATCH /communities/{id}/members/{userId}/role`。平台 operator 视为任意社区 owner 级；
  否则需本社区 owner/admin；owner 可任免 admin/moderator/member，admin 仅可管理 member/moderator 且不能任命 admin；
  不能修改自己、不能设置/修改 owner（409 唯一约束兜底）；目标不是成员 404。
- 查询：`GET /communities/{id}` 统计 memberCount（未注销成员）与 workCount（已发布未删除作品）；
  成员列表按最近活跃倒序（`last_active_at, id` keyset，`role` 过滤、昵称子串搜索、排除已注销）；
  社区作品/推荐均按 `works.community_id` 过滤，作品列表支持 `kind` 过滤。
- 账号注销：删除成员行前记录拥有 owner 的社区；删除后把 owner 转给最早加入的其他成员（无其他成员则社区暂无 owner）。
- 兼容：旧 `/community/members|works|recommended` 为 deprecated 别名，解析为登录用户主社区（游客默认 `c1`）。
- 种子：`c1`（u1 owner、u2 moderator、u3/u4 member；原 6 篇作品）与 `c2`「城市漫步」（u3 owner、u4 member；演示作品 b1 文章、b2 问题）。

### 5.17 社区迭代 2（契约 v5.1）

- 社区列表/创建/编辑：`GET /communities` 仅返回 active 社区，按 `created_at DESC, id DESC` keyset 分页、`q` 名称子串（大小写不敏感）；
  `POST /communities` 校验名称 2–20 字（`trim` 后、无控制字符）、简介 ≤200、规则 ≤1000、头像色取自用户 8 色调色板（默认 `#FDE68A`），
  创建者为 owner 并自动加入；名称唯一索引 `lower(name)` → 冲突 `409 community_name_taken`；按 owner 计数检查 `MAX_COMMUNITIES_PER_USER`（默认 3）→ 超限 `409 community_limit_reached`。
  `PATCH /communities/{id}` 权限为社区 owner/admin 或平台 operator（`manager_role`），支持部分字段更新，仍走同一校验与唯一约束。
- 公告：`community_announcements`（title 1–100、body ≤2000、pinned）；写操作要求 owner/admin/operator；读取公开、创建时间倒序 keyset 分页；
  社区详情 `latestAnnouncement` 取最新一条（`created_at DESC, id DESC`）。
- 置顶/精选：`community_pins(community_id, work_id, kind, pinned_by, pinned_at)`，`kind` 为 `pin`/`feature`；
  仅可置顶/精选**本社区已发布未删除**作品（否则 400，作品不存在 404）；置顶每社区最多 3 篇（幂等重复置顶不占新名额），超限 409 `pin_limit_reached`；`feature` 不限数量；
  写操作同公告权限。`GET /communities/{id}/works?feed=latest|pinned|featured`：latest 走原发布时间排序；pinned/featured 联表 `community_pins`
  按 `pinned_at DESC, work_id DESC` 排序，游标解析为对应 feed 的 `pinned_at`（非该 feed 作品返回空页）；可与 `kind` 过滤组合。
- 举报按社区：`reports.community_id`（创建时由作品/评论所属作品反查；历史数据回填，无法推导回落 `c1`；响应 `Report.communityId`）。
  - 列表/处理权限：平台 `moderator`/`operator` 可访问全部举报（`?communityId=` 可筛选）；
    社区 `owner`/`admin`/`moderator` 仅可访问 `community_members` 中其为管理角色的社区举报（默认过滤到可管理社区；显式 `?communityId=` 指定无权社区 → 403；无任何可管理社区且非平台角色 → 403）；
  - 解决举报时先按举报所属社区校验社区权限，再执行 `dismiss` / `delete_comment` / `delete_work`；
  - `GET /moderation/users`、`PATCH /moderation/users/{id}/role` 仍仅平台 operator。

### 5.18 社区迭代 3（契约 v5.2）

- 成员管理：
  - `DELETE /communities/{id}/members/{userId}`：社区 owner/admin 或平台 operator 可移除成员；不能移除自己（400 `invalid_request`）与 owner（403）；
    admin 不能移除 admin；目标不是成员或社区不存在 404。若目标是该社区的主社区成员，事务内把 `users.community_id` 切到其最早加入的其他社区；
    没有其他已加入社区时回滚并返回 409 `home_community_locked`。
  - `PUT /communities/{id}/owner`：当前社区 owner 或平台 operator 可转让 owner；目标必须是当前成员（404）、不能是自己/已是 owner（400）；
    事务内先把原 owner 降为 `admin`，再把目标升为 `owner`（满足每社区唯一 owner 部分索引）；返回新 owner 的 `CommunityMember`。
- 封禁 / 禁言（`community_bans`）：
  - 禁言 `POST /communities/{id}/members/{userId}/mute`：社区 owner/admin/moderator 或平台 operator；`durationSeconds` 1–2592000、`reason` ≤200；
    moderator 只能禁言 member，admin 不能禁言 admin，任何人不能禁言 owner/自己/已封禁成员；返回 `CommunitySanction`（`banned=false, mutedUntil=now+duration`）。
  - 解禁言 `DELETE .../mute`：同管理权限；无有效禁言返回 404。
  - 封禁 `POST /communities/{id}/bans`：社区 owner/admin 或平台 operator；`reason` ≤200；目标须为当前成员且非 owner/自己，admin 不能封禁 admin；
    事务内删除成员关系、处理主社区切换（规则同成员移除，无其他社区 409 回滚），写入/更新 `community_bans(banned=true, muted_until=NULL)` 并返回 `CommunitySanction`。
  - 解封 `DELETE /communities/{id}/bans/{userId}`：owner/admin/operator；无封禁记录 404；清除封禁行（若仍有禁言则仅将 `banned=false`）。
  - 限制执行：发帖/导入统一走 `communities::ensure_can_post`（社区存在 → 未被封禁/禁言 → 是成员）；评论走 `ensure_not_restricted`；
    `POST /communities/{id}/join` 对被封禁用户返回 `403 community_banned`。错误码：`community_banned`(403)、`community_muted`(403)。
- 社区统计 `GET /communities/{id}/stats`（公开）：成员数（未注销）、已发布未删除作品数、汇总 `views / unique_views / saved_by / likes`、
  作品评论总数、近 7 日加入成员数、近 7 日发布作品数。
- 动态过滤：`GET /activity?communityId=` 在事件查询中对作品事件按 `works.community_id` 过滤；徽章事件通过 `grants.work_id` 关联作品的社区过滤；
  仍支持 `limit` / `cursor` keyset 分页；未知社区返回空列表，`communityId` 含控制字符或过长 400。
- 新增测试 `tests/community_v3.rs`。

### 5.19 社区迭代 4（契约 v5.3）

- 社区归档（无新增迁移，复用 `communities.status`）：
  - `POST /communities/{id}/archive`、`POST /communities/{id}/unarchive`：社区 owner/admin 或平台 operator；返回更新后的 `Community`（含 `myRole`/`latestAnnouncement`）；
  - 归档后只读：`POST /community join`、`POST /works`、`POST /works/import`、`POST /works/{id}/comments`、`POST /works/{id}/publish` 返回 `403 community_archived`；
  - `GET /communities` 仅返回 active 社区；归档社区的详情/成员/作品/推荐/统计/公告仍可读；`/me/communities` 保留并返回 `status=archived`；管理类操作（编辑资料、成员管理、公告/置顶、归档/取消归档）仍允许管理员执行。
- 处分列表：`GET /communities/{id}/bans?limit=&cursor=`，权限为社区 owner/admin/moderator 或平台 operator（普通成员/被处分者 403，未知社区 404）；
  按 `created_at DESC, user_id DESC` keyset 分页；返回 `CommunitySanction[]`（含封禁与禁言记录）。
- 举报目标摘要（响应派生，不改表）：`Report.target: ReportTarget | null`：
  - 作品举报：`{ type: "work", workId, workTitle, authorId, body: null, excerpt }`（`excerpt` 取作品正文摘要）；
  - 评论举报：`{ type: "comment", workId, workTitle, authorId, body, excerpt: null }`（`workId/workTitle` 为所属作品）；
  - 在创建举报、列表、处理举报三处响应中统一由 `reports::hydrate` 批量补齐（按 target_id 批量查 works/comments）。
- 社区内搜索：`GET /communities/{id}/works` 增加 `?q=`（≤50 字符；控制字符按未传处理；`q` 在 `w.title || ' ' || w.body` 上不区分大小写子串匹配），
  与 `kind`、`feed=latest|pinned|featured`、`limit`、`cursor` 可组合；旧别名 `/community/works` 不接受 `q`（或忽略）。
- 新增测试 `tests/community_v4.rs`。

### 5.20 社区排行与发现页（契约 v5.4）

- 无新增迁移；均为公开只读接口：
  - `GET /discover/communities?limit=`：仅 active 社区；每个社区计算 `member_count`（未注销成员）、`work_count`（已发布未删除作品）、
    `recent_members_7d`、`recent_works_7d` 与 `score = member_count*2 + work_count*3 + recent_members_7d*5 + recent_works_7d*4`；
    按 `score DESC, id ASC` 排序；`limit` 默认 10、范围 1–50（超限 400）；按当前查看者（`MaybeUser`）填充嵌套 `community.joined/myRole`；
  - `GET /communities/{id}/leaderboard/members?limit=`：仅当前未注销社区成员；每人统计本社区已发布未删除作品的
    `workCount`、获赞总数 `likesReceived`、在社区作品下发表评论数 `commentCount`，`score = workCount*10 + likesReceived + commentCount`；
    按 `score DESC, workCount DESC, user_id ASC` 排序；`rank` 从 1 递增；返回 `CommunityMemberRanking[]`（嵌套完整 `CommunityMember`）；
  - `GET /communities/{id}/leaderboard/works?limit=`：本社区已发布未删除作品；`commentCount` 为作品评论数，
    `score = unique_views + saved_by*5 + likes*2 + commentCount*3`；按 `score DESC, published_at DESC, id DESC` 排序；返回 `CommunityWorkRanking[]`（嵌套 `WorkSummary`，含统计）。
  - 排行/发现接口 `limit` 默认分别为 20/20/10，超过 50 或 <1 返回 400；未知社区 404；草稿、已删除作品/已注销用户不参与统计。
- 已知口径：排行榜为实时查询（无缓存/快照）；成员榜只统计本社区范围内的作品与评论；作品榜评论数包含该作品下所有评论（含回复）。
- 时间窗口（v5.5）：两个排行榜均支持 `?window=all|7d|30d`（默认 `all`；非法值 400；窗口起点按服务端当前 UTC 时间向前 N 天）：
  - 成员榜：`workCount` 与 `likesReceived` 只统计窗口内发布的作品（获赞取这些作品当前累计 `article_stats.likes`）；
    `commentCount` 只统计窗口内发表（`comments.created_at >= cutoff`）且位于本社区已发布作品下的评论（评论所属作品本身可早于窗口）；
  - 作品榜：仅包含窗口内发布的作品（`works.published_at >= cutoff`）；`commentCount` 仍为作品当前全部评论数，`score` 仍按当前累计统计计算；
  - 排序/`rank`/响应 schema 不变；`limit` 与 `window` 可组合。
- 新增测试 `tests/community_v5.rs`、`tests/community_v6.rs`（回填发布时间/评论时间验证窗口过滤）。

### 5.21 社区自定义等级徽章（契约 v5.6）

- 等级体系：参考 D&D 等级，固定 **1–20 级**（`MAX_BADGE_LEVEL=20`）；每个社区独立配置。
- 名称规则：
  - 默认名称 `社区名称 + lv + 等级`（小写 `lv` 无分隔，如 `Feel 社区lv1`、`Feel 社区lv20`）；默认名不落库，随社区改名动态变化；
  - `PUT /communities/{id}/badge-levels/{level}` 写入 `community_badge_levels` 覆盖名称（1–30 字，去首尾空白，禁止控制字符；`level` 需为 1–20 整数）；
  - `DELETE` 删除覆盖行恢复默认名（幂等返回 `custom=false`）；
  - `GET /communities/{id}/badge-levels` 公开返回 1..20 全量：`{level, name, custom}`。
  - 配置权限：社区 owner/admin 或平台 operator（复用 `manager_role`）。
- 成员徽章：
  - `community_member_badges` 主键 `(community_id, user_id)`，每社区每人至多一枚；重新授予会替换等级并刷新 `awardedAt`/`awardedBy`；
  - 授予/撤销权限：社区 owner/admin/moderator 或平台 operator（允许授予自己，目标必须是当前社区成员，否则 404；等级越界 400）；
  - 成员退出、被移除、被封禁、账号注销时事务内清理其该社区徽章；社区删除级联清理；授予/撤销更新后成员列表与排行即时读取最新名称。
- 展示：
  - `CommunityMember` 增加必填 `communityBadge: CommunityBadge | null`（`{level, name, awardedAt}`），成员列表、角色调整、转让 owner 响应、成员贡献排行榜嵌套成员均包含；
  - 成员列表/排行 SQL 左连接徽章与等级覆盖表，名称随自定义等级名、社区改名实时计算；
  - `GET /me/community-badges` 返回当前用户全部社区徽章（含 `communityName`），按 `awarded_at DESC, community_id DESC`。
- 新增迁移 `0013_community_badges.sql`；新增测试 `tests/community_v7.rs`（配置默认/自定义/改名同步/重置与权限、成员授予展示与我的徽章、退出/移除/封禁/注销清理）。
- 说明：当前为手动授予等级徽章；如需按贡献自动升级（XP/阈值/自动发徽章）可作为后续迭代。

### 5.22 社区贡献经验与自动升级（契约 v5.7）

- 数据：`community_xp_events(community_id, user_id, kind, ref_id, amount, created_at)` 经验流水，唯一键 `(community_id, user_id, kind, ref_id)` 保证事件幂等；
  `community_member_xp(community_id, user_id, xp, level, updated_at)` 成员累计经验与等级（主键 `(community_id, user_id)`）。
- 经验规则（仅当前社区成员可获得；`XP_LEVEL_THRESHOLDS` 是标准 D&D 5e 1–20 级累计经验表）：
  - 发帖 `work`：`+20`，`ref_id = work_id`，发布文章/视频/问题/回答统一按发布时的作品计入一次；已发布作品下架/删除不扣经验，重复发布被唯一键去重；
  - 获赞 `like`：作者 `+5`，`ref_id = "{work_id}:{liker_id}"`，排除自赞；点赞者须为当前社区成员（作者成员资格在奖励时校验）；取消点赞不扣经验，重复点赞同一点赞者不再计；
  - 评论 `comment`：评论作者 `+5`，`ref_id = comment_id`（含回复，每条一次）；作者须为当前社区成员；
  - 每日活跃 `active`：`+10`，`ref_id = 当前 UTC 日期（YYYY-MM-DD）`，社区成员当日首次发帖/评论/点赞任一时触发一次。
  - 等级：`level_for_xp(xp)` 返回阈值不超过 `xp` 的最高等级（1–20）；`next_level_threshold(level)` 返回下一级阈值，Lv20 为 `null`。
- 自动发徽章：每次成功写入新经验事件后，计算新等级；若成员当前尚无 `community_member_badges` 记录，或新等级高于当前徽章等级，则自动 upsert 为该等级（`awarded_by = NULL`，`awarded_at = now()`）；
  若手动授予的徽章等级更高则保留；撤销徽章后下一次经验事件会按当前等级重新自动发放。
- 事务与幂等：发帖（`works::publish` 事务）、评论（`comments::create` 事务）、点赞（`works::toggle_like` 事务）在同一个数据库事务中执行经验处理；流水插入使用 `ON CONFLICT DO NOTHING`。
- 清理：退出/被移除/被封禁时删除该成员在本社区的经验流水、经验记录与徽章；账号注销删除其全部相关记录；社区删除级联清理。
- 查询：`GET /communities/{id}/members/{userId}/xp` 公开返回 `CommunityMemberXp`（非成员 404）；成员贡献排行榜 `CommunityMemberRanking` 增加 `xp`、`level`。
- 新增迁移 `0014_community_xp.sql`；新增测试 `tests/community_v8.rs`。

### 5.13 文章上传（契约 v4.3）

**媒体（图片）**：`POST /media` 接收 multipart `file`，按**文件头**识别 png / jpeg / webp / gif
（不信任客户端声明的 Content-Type；声明与文件头不一致返回 415），上限 `MEDIA_MAX_BYTES`（默认 5MB），
文件存 `MEDIA_DIR`（默认 `./data/media`）、元数据存 `media` 表；返回 `{id, url, mime, size}`。
`GET /media/{id}` 公开读取，带 `Cache-Control: public, max-age=31536000, immutable`；
id 只允许字母数字与下划线，避免路径穿越。作品 `coverUrl` 可直接使用返回的 `/media/{id}`。

**文章文件导入**：`POST /works/import` 接收 multipart `file`（Markdown / 纯文本，≤256KB、必须 UTF-8），
首个非空行作为标题（去掉 `# ` 前缀），其余作为正文（≤20000 字），生成 `draft` 后走正常编辑/发布链路。
客户端声明的 MIME 不做限制（.md 常被传成 `application/octet-stream`），以 UTF-8 与正文校验为准。

v4.5 起可同时上传可选字段 `cover`（封面图片，校验规则同 `POST /media`）与 `coverColor`
（1–32 字符，空白回退 `#E5E7EB`）：封面先落媒体库，草稿的 `coverUrl` 指向 `/media/{id}`。

### 5.12 用户注销（契约 v4.2）

`DELETE /me` 在一个事务里完成：

1. 匿名化用户：昵称改为 `已注销用户` + id 后缀，`initial` 置 `注`、头像灰、角色回 `member`，写 `users.deleted_at`；
2. 软删除该用户所有作品（`works.deleted_at`），社区列表/推荐/详情/动态全部不可见；
3. 删除手机号绑定（`user_identities`）与全部会话 token，所有设备立刻掉线；
4. 评论保留，作者显示为「已注销用户」；徽章与举报记录保留（徽章证据作品标题仍可解析）。

注销后手机号可重新注册为新账号（新 id、`member` 角色、无历史作品）。
`GET /users/{id}`、社区成员列表对已注销用户返回 404 / 不出现。

### 5.10 作品发布（契约 v1.2 / v3.0 补充）

> v3.0 补充：作者可 `POST /works/{id}/unpublish` 下架（回到 draft、清空 `publishedAt`），
> 或 `DELETE /works/{id}` 软删除（写 `deleted_at`，所有读取按 404 处理，徽章证据作品仍保留标题）。

v1.0/v1.1 只有作品读取，内容靠种子导入；v1.2 补上发布链路：

```
POST /works               → 创建 draft（同时建 article_stats 行，统计从 0 开始）
PATCH /works/{id}         → 仅自己的 draft；已发布 409 work_locked；他人 404
POST /works/{id}/publish  → draft → published，写 published_at；重复发布 409 already_published
```

- 校验：标题 trim 后 1–100 字、无控制字符；正文 ≤20000 字（允许换行/制表符）；
  `coverColor` 1–32 字；`coverUrl` 可空，否则必须是 http(s) 且 ≤2048；
  `kind=video` 必须给正整数 `durationSeconds`，`kind=article` 不接受。
- 发布后自动进入社区列表 / 推荐 / 作者的作品列表；动态从 `works.published_at` 派生，无需额外写入。
- 发布后不可编辑（v1.2 只开放草稿编辑）；删除/下架未在 v1.2 定义。
## 6. 一致性与并发

| 场景 | 处理 |
| --- | --- |
| 计数（`views / unique_views / saved_by / likes`） | 与明细写在同一事务；`UPDATE ... SET x = x + 1` 原子自增，不做「读-算-写」 |
| 双击点赞 / 收藏 | `PUT` 切换天然非幂等，前端需去抖；后端用行锁 + 事务保证计数与明细一致 |
| UV 并发上报 | 依赖主键冲突判定，插入成功者才加 `unique_views` |
| 徽章 job 并发/重跑 | 唯一约束 + `ON CONFLICT DO NOTHING`；单实例调度，多副本部署时用 `pg_advisory_lock` |
| 删除评论与回复 | 外键级联在单语句内完成；`comment_count` 在应用层同事务修正 |
| 隔离级别 | 默认 `READ COMMITTED` 足够；无需串行化 |

## 7. 鉴权与安全（对齐 [authorization.md](../feel-contracts/authorization.md)）

1. 两个提取器：`AuthUser`（缺失 → 401 `unauthorized`）与 `MaybeUser`（游客为 `None`）。读接口用 `MaybeUser`，写接口用 `AuthUser`。
2. 资源级鉴权在服务层：删除评论校验 `author_id`，不足 → 403；不得依赖前端隐藏按钮。
3. 隐私：游客读接口不返回收藏/点赞明细；草稿对非作者返回 404（不暴露存在性）。
4. token 只存哈希；日志不打印 token、手机号（脱敏为 `138****0000`）。
5. 所有鉴权失败统一错误体。角色体系在 v4 落地：`users.role` 为 `member / moderator / operator`。
   v4.6 起采用角色 → 权限（RBAC）映射，权限在请求时由当前角色实时派生：

   | 权限 | member | moderator | operator | 对应接口 |
   | --- | --- | --- | --- | --- |
   | （登录用户基础能力） | ✓ | ✓ | ✓ | 内容/评论/上传/举报 |
   | `reports:read` | — | ✓ | ✓ | `GET /moderation/reports` |
   | `reports:resolve` | — | ✓ | ✓ | `POST /moderation/reports/{id}/resolve` |
   | `roles:manage` | — | — | ✓ | `GET /moderation/users`、`PATCH /moderation/users/{id}/role` |

   `Session.permissions` 返回当前会话权限数组（游客为空）；角色变更后同一 token 的权限即时生效。
   运营账号由 `OPERATOR_PHONES` 登录/注册时提升；角色变更不能改自己。
   v5.0 起新增社区级角色（`community_role`：owner/admin/moderator/member），与平台 RBAC 独立并存：
   - 发帖/导入要求是目标社区成员（403 `not_community_member`）；回答必须与问题同社区；
   - 加入/退出：owner 不能直接退出；退出主社区自动切换到其他已加入社区，否则 409；注册自动加入主社区；
   - 角色管理：平台 operator 可管理任意社区；否则仅本社区 owner/admin；owner 可任免 admin/moderator/member，
     admin 仅可管理 member/moderator 且不能任命 admin；不能改自己、不能设/改 owner；
   - 注销 owner 时社区 owner 转给最早加入的其他成员；旧 `/community/*` 保留为兼容别名（deprecated）。
   - v5.1 社区管理权限：社区 owner/admin 可编辑社区、管理公告与置顶/精选；社区 owner/admin/moderator 可查看并处理本社区举报（平台 moderator/operator 仍可处理全部举报）。
   - v5.2 成员与处分：owner/admin/平台 operator 可移除成员（admin 不能移除 admin/owner）、转让 owner、封禁成员（owner/admin/operator）；owner/admin/moderator/平台 operator 可禁言成员（moderator 仅可禁言 member，admin 不能禁言 admin）；被禁言/封禁用户不能在该社区发帖、导入、评论。
   - v5.3 归档：owner/admin/平台 operator 可归档/取消归档社区；归档后禁止加入、发帖、导入、评论、发布草稿（`403 community_archived`），读取与管理接口保留。
   - v5.6 社区等级徽章：owner/admin/平台 operator 可配置 1–20 级徽章名称；owner/admin/moderator/平台 operator 可授予或撤销成员的社区等级徽章（目标须为当前成员；退出/移除/封禁/注销自动清理）。
   - v5.7 经验自动升级：经验仅由社区贡献事件自动写入（无手动加经验/改等级接口），自动发徽章为系统行为（`awarded_by = NULL`）；成员退出/移除/封禁/注销时清理其经验与徽章。
6. 无跨域需求（同源部署），CORS 默认关闭；如接管理后台再按来源白名单开启。

## 8. 配置、迁移与运维

| 配置项 | 示例 | 说明 |
| --- | --- | --- |
| `DATABASE_URL` | `postgres://feel@localhost/feel` | sqlx 连接串 |
| `BIND_ADDR` | `0.0.0.0:8080` | 监听地址 |
| `SMS_MOCK_CODE` | `123456` | 重置密码的 mock 短信验证码（开发/演示用） |
| `MAX_COMMUNITIES_PER_USER` | `3` | 每用户可创建的社区数量上限（v5.1） |
| `ENABLE_DEV_API` | `true`（开发）/ `false`（生产） | 是否挂载 `/dev/*` |
| `ENABLE_SCHEDULER` | `true` | 关闭后只跑 HTTP（多副本时仅一个副本开） |
| `BADGE_DISPATCH_AT` | `03:00` | T+1 派发时刻（UTC） |
| `TOKEN_TTL_DAYS` | `30` | 会话 token 有效期（天） |
| `RUST_LOG` | `info,feel=debug` | 日志级别 |
| `MEDIA_DIR` | `./data/media` | 上传图片存放目录 |
| `MEDIA_MAX_BYTES` | `5242880` | 单张图片上限（字节） |

UV 的「天」按 `UV_DAY_TZ` 归日（默认 UTC，例如 `+08:00`），与 T+1 派发时刻口径一致。

- 迁移：`migrations/` 顺序执行，启动时校验 `_sqlx_migrations` 一致，缺迁移直接失败退出。
- 种子：`/dev/reset` 与集成测试共用 `seed.rs`，包含单社区、若干用户、图文/视频作品、规则集。
- 健康检查：`GET /healthz`（不进契约，运维用）返回 DB 连通性与版本。
- 备份：每日 `pg_dump`，`grants.snapshot` 与 `activity_events` 属不可再生数据，恢复演练覆盖。

## 9. 开发演示接口

- 编译特性 `dev-api` + 运行开关 `ENABLE_DEV_API` 双重控制；生产构建不编译该模块（`#[cfg(feature = "dev-api")]`），而非仅路由层隐藏（G-09）。
- 四个接口都要求登录（契约 v1.2）：误开开关时，未登录请求也拿不到清库能力；生产仍应保持 `ENABLE_DEV_API=false`。
- `advance-day` 与定时任务走同一 `dispatch_badges()`，保证演示即真实逻辑。
- `simulate-reads` 只加 `unique_views`（不写 `work_view_days`），仅用于演示排序效果。
- `reset` 需在非生产环境执行；`switch-user` 签发目标用户 token，便于前端联调。

## 10. 测试策略

| 层级 | 内容 |
| --- | --- |
| 单元 | 错误映射、评论 `parentId` 归一化、UV 日界、昵称 30 天窗口、热度排序比较器 |
| 集成（`sqlx::test` + 临时库） | 每个端点正常路径 + 错误码；并发点赞切换；UV 并发首日；job 重跑幂等；级联删除 |
| 契约测试 | 用 [openapi.yaml](../feel-contracts/openapi.yaml) 对运行中的服务跑 `schemathesis`（覆盖 23 个路径、schema、状态码）；与 mock 响应做字段级对比（mock 导出 JSON fixture） |
| 数据校验 | `grants_dedupe_uq`、`users_nickname_uidx` 用「预期冲突」用例显式验证 |
| CI | `cargo test` → `sqlx migrate run` → 启动服务 → schemathesis → 失败阻断合并 |

## 11. 里程碑

| 阶段 | 交付 | 验收 |
| --- | --- | --- |
| M1 骨架 | config / error / db / 迁移 / 健康检查 / 会话与登录登出（已实现） | `GET /session`、`POST /auth/login` 通过契约用例 |
| M2 作品与统计 | 作品详情、社区列表、UV、收藏、点赞（已实现） | 热度排序与计数口径通过集成测试 |
| M3 评论 | 两级楼中楼、级联删除、计数（已实现） | 深度、200 字、403 用例通过 |
| M4 用户与反馈 | 第一印象、三档反馈、连接、我的主页（已实现） | 连接对称性、`alreadyReacted` 通过 |
| M5 徽章 | 规则、T+1 job、徽章详情、我的徽章（已实现） | job 重跑 `granted=0`；快照不被后续统计改变 |
| M6 动态与收尾 | 动态、dev 接口、种子数据（已实现） | 30 条上限与相关人集合通过 |
| M7 契约门禁 | schemathesis 接入 CI、契约缺口回写 v1.1（已实现：子模块 `1188254`） | 契约测试 0 失败 |

### M7 落地记录

- 契约测试：`schemathesis run … -w 1`，覆盖 23 个路径；多组随机种子 0 失败。
  单 worker 是必须的：`/dev/reset` 会清空数据，并发会与其它用例互相干扰。
- 契约测试抓到并修复了三类实现缺陷：路径 / 正文里的 NUL 等控制字符直传 PostgreSQL 会 500（现统一 400）；
  JSON Schema 的 `integer` 允许 `1.0`，请求体改用 `f64` 接收再校验整值；
  鉴权在请求体之前失败时服务端提前响应并关闭连接（客户端 WinError 10053），
  现由 `buffer_request_body` 中间件先读完全部 body（上限 2 MB，超出 413）再进入提取器。
- 回写 v1.1：已提交进契约子模块并推送（`1188254`）——公开读接口 `security: []`（G-01）、
  写接口缺失的 401/400/404 声明（G-02）、标识参数格式约束、`/dev/*` 免鉴权与上限、`Session.token`（G-14）。
  G-04 / G-05 / G-08 / G-12 留待 v2。

### P0 / P1 落地记录（M7 之后）

- **P0**（契约 v1.2，子模块 `541747e`）：作品发布链路（`POST /works`、`PATCH /works/{id}`、
  `POST /works/{id}/publish`）、内存固定窗口限流（429 + `Retry-After`）、`/dev/*` 要求登录。
- **P1**（契约 v1.3，子模块 `2e3a8d5`）：`/me/works` 支持 `status`（修复草稿无法再列出的缺口）、
  社区列表 / 我的作品 / 评论 / 动态的 keyset 分页（`limit` + `cursor`，游标即上一页最后一条的 id，
  无法解析的游标返回空页而不是报错）、`reconcile_stats` 计数核对任务（每日随派发执行，只告警不修复）、
  `UV_DAY_TZ` 落地（固定偏移，默认 UTC）。
- **v2.0**（契约子模块 `0cd9625`）：列表改用 `WorkSummary`（`excerpt` + `stats`，不含 `body`），
  推荐/社区/我的作品直接带统计；删除未使用的 `CommunityArticle`。
- **v3.0**（契约子模块 `dd93ae1`）：评论点赞/编辑/举报、作品下架/软删除、举报审核；
  迁移 `0002_comments_reports.sql`。
- **v4.0**（契约子模块 `493cadd`）：角色体系 `member / moderator / operator`，审核改角色鉴权，
  作品举报与 `delete_work` 审核动作，角色变更接口与 `OPERATOR_PHONES` 引导；迁移 `0003_roles_work_reports.sql`。
- **v4.1.0**（契约子模块 `9054897`）：`POST /auth/refresh` 轮换刷新（旧 token 立即失效）。
- **v4.2.0**（契约子模块 `1cd28d6`）：`DELETE /me` 注销账号（匿名化、失效会话、软删除作品，手机号可重新注册）；
  迁移 `0004_user_deletion.sql`。
- **v4.3.0**（契约子模块 `d1a2ef3`）：文章上传——`POST /media` / `GET /media/{id}` 图片上传与读取、
  `POST /works/import` 文本/Markdown 导入草稿、`coverUrl` 支持 `/media/{id}`；迁移 `0005_media.sql`。
- **v4.4.0**（契约子模块 `89e9661`）：开放注册 `POST /auth/register`（手机号 + 昵称，成功后自动登录），
  登录改为只接受已注册手机号（`404 account_not_found`）。
- **v4.5.0**（契约子模块 `e7376af`）：`POST /works/import` 支持一并上传 `cover` 封面图与 `coverColor`。
- **v4.6.0**（契约子模块 `db507b0`）：基于角色的权限管理——`Permission`（reports:read / reports:resolve /
  roles:manage）、`Session.permissions`、`GET /moderation/users`（role 筛选 + keyset 分页）。
- **v4.7.0**（契约子模块 `cfcfff6`）：问答——`Work.kind` 增加 `question` / `answer`、`questionId` 关联、
  `GET /works/{id}/answers` 回答列表、删除问题级联软删除回答；迁移 `0006`（枚举值）与 `0007`（`question_id`）。
- **v4.7.1**（契约子模块 `e3c79ec`）：`GET /works/{id}/answers` 补 `security: []`；存储按方案 B 重构（迁移 `0008`：`works` 基表 + `work_videos` / `work_answers` 扩展表，复合外键保证扩展行与 `kind` 一致），对外契约不变。
- **v4.8.0**（契约子模块 `3ec3aa6`）：密码注册与密码登录——`POST /auth/register` 增加 `password`（8–64 字，Argon2id 哈希存 `users.password_hash`，迁移 `0009`）、`POST /auth/login` 改为 `{phone, password}`；错误密码 `401 invalid_credentials`；移除 `SMS_MOCK_CODE`；演示账号密码 `feel-demo-123456`。
- **v4.8.1**（契约子模块 `bd3138a`）：`PATCH /me` `avatarColor` 声明 8 色枚举；新增 `schemathesis.toml` 关闭契约测试自动注册/登录。
- **v4.9.0**（契约子模块 `dad7940`）：新增 `PATCH /me/password`（修改密码，保留当前会话）与 `POST /auth/password/reset`（验证码重置，撤销全部会话）；新错误码 `invalid_current_password`（400）与 `invalid_code`（401）。
- **v4.9.1**（契约子模块 `411b672`）：重置密码验证码错误由 `400 invalid_code` 调整为 `401 invalid_code`（凭证校验失败语义）。
- **v5.0.0**（契约子模块 `3e57b64`）：社区维度——多社区资料与 `community_members`（迁移 `0010`），社区详情/成员/加入退出/我的社区/角色管理，社区作品与推荐按社区隔离（支持 `kind` 筛选），发帖归属社区与回答同社区校验；旧 `/community/*` 标记 deprecated 兼容别名；种子新增社区 `c2` 与演示作品 `b1/b2`。
- **v5.1.0**（契约子模块 `0cc4038`）：社区迭代 2（迁移 `0011`）——社区列表/创建/编辑（名称唯一、创建上限配置 `MAX_COMMUNITIES_PER_USER`）、公告 CRUD 与社区详情 `latestAnnouncement`、置顶/精选（每社区置顶最多 3 篇）与作品列表 `feed=latest|pinned|featured`、举报归属社区（`Report.communityId`）及社区 owner/admin/moderator 的举报审核范围；新增错误码 `community_name_taken`、`community_limit_reached`、`pin_limit_reached`；新增测试 `tests/community_v2.rs`。
- **v5.2.0**（契约子模块 `058b4b6`）：社区迭代 3（迁移 `0012`）——移除成员（`DELETE /communities/{id}/members/{userId}`）、转让 owner（`PUT /communities/{id}/owner`）、禁言/解禁言、封禁/解封（`community_bans`，新增错误码 `community_banned`/`community_muted`，发帖/导入/评论限制）、社区统计（`GET /communities/{id}/stats`）、动态按社区过滤（`/activity?communityId=`）；新增 schema `CommunitySanction`、`CommunityStats`；新增测试 `tests/community_v3.rs`。
- **v5.3.0**（契约子模块 `dfedf69`）：社区迭代 4（无新迁移）——社区归档/取消归档（归档只读，错误码 `community_archived`）、`GET /communities/{id}/bans` 处分列表、举报响应增加 `target` 目标摘要（`ReportTarget`，覆盖创建/列表/处理）、社区作品列表 `?q=` 社区内搜索；新增测试 `tests/community_v4.rs`。
- **v5.4.0**（契约子模块 `0af798c`）：社区迭代 5（无新迁移）——成员贡献排行（`GET /communities/{id}/leaderboard/members`）、作品热度排行（`GET /communities/{id}/leaderboard/works`）、社区推荐发现页（`GET /discover/communities`）；新增 schema `CommunityRecommendation`、`CommunityMemberRanking`、`CommunityWorkRanking`；新增测试 `tests/community_v5.rs`。
- **v5.5.0**（契约子模块 `f86ad68`）：社区迭代 6（无新迁移）——成员/作品排行榜增加 `?window=all|7d|30d` 时间窗口（成员榜按窗口内作品与窗口内评论统计，作品榜按窗口内发布作品过滤）；新增测试 `tests/community_v6.rs`。
- **v5.6.0**（契约子模块 `24140dc`）：社区迭代 7（迁移 `0013`）——D&D 风格 1–20 级社区自定义徽章：等级名称配置（默认 `社区名称+lv+等级`、自定义覆盖、重置）、成员徽章授予/撤销与 `CommunityMember.communityBadge` 展示、`GET /me/community-badges`；新增 schema `CommunityBadge`、`CommunityBadgeLevel`、`MyCommunityBadge`；新增测试 `tests/community_v7.rs`。
- **v5.7.0**（契约子模块 `121b6d4`）：社区迭代 8（迁移 `0014`）——社区贡献经验与自动升级：发帖/获赞/评论/每日活跃自动累积经验（D&D 5e 1–20 级阈值），升级或首次获得经验自动发放/更新等级徽章；`GET /communities/{id}/members/{userId}/xp`；`CommunityMemberRanking` 增加 `xp`/`level`；新增 schema `CommunityMemberXp`；新增测试 `tests/community_v8.rs`。

## 12. 契约缺口与待决问题

实现过程中发现的、需要契约 owner 确认的问题。先按下方默认值实现，确认后回写 `feel-contracts`（§4 流程）。`v1.1` 已解决 G-01 / G-02 / G-14（子模块 `1188254`），`v1.2` 补了发布链路、限流声明与 `/dev/*` 鉴权（子模块 `541747e`），其余仍按「默认实现」运行。

| 编号 | 问题 | 影响 | 默认实现 |
| --- | --- | --- | --- |
| G-01 ✅v1.1 | 根级 `security: bearerAuth` 对全部操作生效，仅 `/session`、`/auth/login` 覆盖为公开，与「游客可读」矛盾 | 按契约语义，所有读接口都需鉴权 | 读接口按业务规则开放；v1.1 已给公开 GET 补 `security: []` |
| G-02 ✅v1.1 | 写接口未声明 401/403/404 | 契约测试无法校验未登录与越权行为 | 按错误码表返回；v1.1 已补 401 / 400 / 404 声明 |
| G-03 | `POST /works/{id}/views` 未说明是否需登录 | 游客阅读是否计 UV、是否报 401 不明确 | 允许游客，UV 只对已登录账号去重（A-04） |
| G-04 ✅v2 | `CommunityArticle` schema 定义但无端点引用，社区列表不含统计 | 社区卡片拿不到阅读/收藏数 | v2 删除 `CommunityArticle`，列表改 `WorkSummary` 并带 `stats` |
| G-05 ✅v2 | `Work.body` 为必填，列表接口返回全文 | 列表响应体积随正文增长 | v2 列表改 `WorkSummary`（`excerpt` + `stats`，无 `body`），详情仍返回全文 |
| G-06 | `Work` 与 `Article` 命名混用（`ArticleStats.articleId`、mock 名 `fetchMyArticles`、`simulate-reads` 的 `articleId`） | 后端 DTO 需双命名映射 | 内部统一 `work`，仅在契约要求的字段名上保留 `articleId` / `article` |
| G-07 | `MyProfile.preview` 与 `wall` 语义未定义 | 无法实现两个数组的区分 | `preview` = 影响力前 3，`wall` = 前 20（A-02） |
| G-08 ✅v1.3 | 列表/评论无分页 | 热门作品评论全量序列化 | v1.3 给社区列表、我的作品、评论、动态加 `limit` + `cursor` keyset 分页；推荐仍固定前 20 |
| G-09 | `/dev/*` 仅约定「仅开发包」，未约定后端关闭方式 | 生产误开演示接口的风险 | 编译特性 + 环境变量双重关闭 |
| G-10 ✅v4.1 | 契约未定义登录 token 的有效期与刷新 | 前端会话失效处理不确定 | token 30 天有效；v4.1 增加 `POST /auth/refresh` 轮换刷新 |
| G-11 | D-01 要求「停留 ≥ 10s 才计阅读」，但 `POST /works/{id}/views` 无时长字段 | 服务端无法验证停留时长，刷量拦不住 | 信任客户端；v1.1 可加 `dwellMs` 并做阈值校验 |
| G-12 ✅v1.3 | 契约未定义「天」的时区（影响 UV 归日与 T+1 派发窗口） | 跨时区用户 UV 归属不一致，派发时刻漂移 | `UV_DAY_TZ` 实现为固定偏移（默认 UTC）；契约 v1.3 注明 |
| G-13 | 评论 200 字未定义计数单位（Unicode 标量 / UTF-16 code unit / 字节） | 表情与生僻字导致前后端判定不一致 | 服务端按 Unicode 标量计，契约 v1.1 明确单位 |
| G-15 ✅v1.2 | 契约没有作品创建/发布接口，v1.0/v1.1 内容只能靠种子导入 | 「用户发作品」链路缺失，动态与徽章都建立在已有作品上 | v1.2 已补 `POST /works`、`PATCH /works/{id}`、`POST /works/{id}/publish` |
| G-16 ✅v1.2 | 契约未声明限流，写接口可被无限刷 | 无 429 语义，客户端无法退避 | 服务端按 token/IP 固定窗口限流；v1.2 全量补 `429 TooManyRequests` |
| G-14 ✅v1.1 | `Session` schema 没有 `token` 字段，但契约正文写「token 由 `POST /auth/login` 返回」 | 客户端拿不到 Bearer token | 登录响应返回 `token`；v1.1 已把可选 `token` 写入 `Session` |

### 假设（实现先采纳，待评审）

| 编号 | 假设 |
| --- | --- |
| A-01 | `POST /auth/login` 首次登录自动建号：默认昵称「用户+手机尾号 4 位」、`initial` 取昵称首字、`avatarColor` 按 8 色轮转；首次登录不计入 30 天改名限制 |
| A-02 | `MyProfile.preview` 取影响力前 3 枚徽章（详情页头部展示），`wall` 取前 20 枚；两者都不可隐藏或挑选 |
| A-03 | 草稿仅作者本人可读；他人访问返回 `404 not_found` 而非 `403` |
| A-04 | 游客可上报阅读并计入总阅读，但不产生 UV（无账号可去重）；如需改变先定 G-03 |
| A-05 | 反馈可改档（`feel` → `pass`）；已建立的连接不因改档而撤销（契约未定义撤销语义） |
| A-06 | 社区成员列表上限取 50、社区代表作取 20（契约只给页面展示 5 篇的行为约束，接口不裁剪全部） |

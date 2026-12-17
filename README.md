# feel

Feel 社区服务端（Rust）。接口以 [docs/feel-contracts](docs/feel-contracts)（Git 子模块）为唯一事实来源，工程设计见 [docs/design/system-design.md](docs/design/system-design.md)。

## 当前进度

M1–M6 + P0/P1 + v2 至 v5.7 已完成：契约 v5.7 的 69 个路径 / 84 个操作全部实现（含社区维度迭代 1–8、社区自定义等级徽章与自动经验升级、问答、密码认证、RBAC 权限、文章上传与导入封面）。

| 端点 | 说明 |
| --- | --- |
| `GET /healthz` | 运维健康检查（不在契约内），DB 不通返回 503 |
| `GET /api/v1/session` | 当前会话：`{ signedIn, user }`，游客可读 |
| `POST /api/v1/auth/register` | 手机号 + 昵称 + 密码（8–64 字）注册，成功即登录；重复 409、弱密码 400 `invalid_password`（v4.8） |
| `POST /api/v1/auth/login` | 手机号 + 密码登录；密码错误 401 `invalid_credentials`，未注册 404 `account_not_found`（v4.8） |
| `POST /api/v1/auth/password/reset` | 忘记密码重置（手机号 + 验证码 + 新密码，撤销全部会话）；验证码错误 401 `invalid_code`、未注册 404 `account_not_found`（v4.9） |
| `PATCH /api/v1/me/password` | 修改密码（当前密码 + 新密码，保留当前会话并撤销其他会话）；当前密码错 400 `invalid_current_password`（v4.9） |
| `POST /api/v1/auth/logout` | 使当前 Bearer token 失效，返回 204 |
| `POST /api/v1/auth/refresh` | 轮换 token：旧 token 立即失效，返回新 `Session`（含新 `token`） |
| `DELETE /api/v1/me` | 注销账号：匿名化资料、失效全部会话、隐藏作品；手机号可重新注册 |
| `GET /api/v1/discover/communities` | 社区发现/推荐页（公开；活跃社区按热度分排序：成员×2 + 作品×3 + 7 日新增成员×5 + 7 日新增作品×4；`?limit=` 默认 10 最多 50；含 `joined`/`myRole`）（v5.4） |
| `GET /api/v1/communities` | 社区列表（公开活跃社区，创建时间倒序；`?q=&limit=&cursor=` 名称搜索与 keyset 分页）（v5.1） |
| `POST /api/v1/communities` | 创建社区（创建者为 owner 并自动加入；每用户上限 `MAX_COMMUNITIES_PER_USER`；重名 409 `community_name_taken`、超限 409 `community_limit_reached`）（v5.1） |
| `GET /api/v1/communities/{id}` | 社区详情：资料、成员数、已发布内容数、我的角色与是否加入、最新公告摘要 `latestAnnouncement`（v5.0/v5.1） |
| `PATCH /api/v1/communities/{id}` | 编辑社区资料（owner/admin 或平台 operator；名称唯一冲突 409 `community_name_taken`）（v5.1） |
| `GET /api/v1/communities/{id}/stats` | 社区统计：成员数、已发布作品数、阅读/去重阅读/收藏/点赞汇总、评论数、7 日新增成员与作品（v5.2） |
| `GET /api/v1/communities/{id}/leaderboard/members` | 成员贡献排行（公开；`works×10 + 获赞 + 评论`，同分按作品数、用户 id；`?window=all|7d|30d&limit=` 默认 20 最多 50；含社区经验 `xp` 与等级 `level`；返回 `CommunityMemberRanking[]`）（v5.4/v5.5/v5.7） |
| `GET /api/v1/communities/{id}/leaderboard/works` | 作品热度排行（公开；`去重阅读 + 收藏×5 + 点赞×2 + 评论×3`，同分按发布时间/作品 id；`?window=all|7d|30d&limit=` 默认 20 最多 50；窗口内仅包含窗口发布作品、分数仍用累计统计；返回 `CommunityWorkRanking[]`）（v5.4/v5.5） |
| `POST /api/v1/communities/{id}/archive` | 归档社区（owner/admin 或平台 operator；归档后只读，禁止加入/发帖/导入/评论/发布，错误码 `community_archived`）（v5.3） |
| `POST /api/v1/communities/{id}/unarchive` | 取消归档（owner/admin 或平台 operator）（v5.3） |
| `GET /api/v1/communities/{id}/members` | 社区成员（`?role=&q=&limit=&cursor=`，最近活跃倒序、keyset 分页；含 `communityBadge`）（v5.0/v5.6） |
| `POST /api/v1/communities/{id}/join` | 加入社区（幂等，返回成员关系）（v5.0） |
| `DELETE /api/v1/communities/{id}/join` | 退出社区（owner 409 `owner_cannot_leave`；退出主社区会切换或 409 `home_community_locked`）（v5.0） |
| `GET /api/v1/me/communities` | 我加入的社区（含角色与加入时间）（v5.0） |
| `GET /api/v1/me/community-badges` | 我获得的社区等级徽章（含社区名、等级、名称、授予时间，按授予时间倒序）（v5.6） |
| `GET /api/v1/communities/{id}/badge-levels` | 社区等级徽章配置（公开；固定 D&D 风格 1–20 级，默认名称「社区名称+lv+等级」如 `Feel 社区lv1`；返回 `level/name/custom`）（v5.6） |
| `PUT /api/v1/communities/{id}/badge-levels/{level}` | 设置某级自定义徽章名称（owner/admin 或平台 operator；1–30 字，去首尾空白、禁止控制字符）（v5.6） |
| `DELETE /api/v1/communities/{id}/badge-levels/{level}` | 重置某级为默认名称（幂等，返回 `custom=false`；默认名随社区改名变化）（v5.6） |
| `PUT /api/v1/communities/{id}/members/{userId}/badge` | 授予/调整成员社区等级徽章（owner/admin/moderator 或平台 operator；目标须为当前社区成员；1–20 级，每社区每人一枚，重复授予替换并刷新 `awardedAt`）（v5.6） |
| `DELETE /api/v1/communities/{id}/members/{userId}/badge` | 撤销成员社区徽章（无徽章 404；成员退出/被移除/被封禁/注销时自动清理）（v5.6） |
| `GET /api/v1/communities/{id}/members/{userId}/xp` | 成员社区贡献经验与等级（公开；目标须为当前成员；`{xp, level 1–20, nextLevelXp（满级 null）, updatedAt（无经验 null）}`；发帖/获赞/评论/每日活跃自动累积经验，升级自动发徽章）（v5.7） |
| `PATCH /api/v1/communities/{id}/members/{userId}/role` | 设置社区成员角色（owner/admin/平台 operator；不能设 owner、不能改自己）（v5.0） |
| `DELETE /api/v1/communities/{id}/members/{userId}` | 移除社区成员（owner/admin 或平台 operator；不能移除 owner/自己；主社区且无其他社区 409 `home_community_locked`）（v5.2） |
| `PUT /api/v1/communities/{id}/owner` | 转让社区 owner（当前 owner 或平台 operator；原 owner 降为 admin）（v5.2） |
| `POST /api/v1/communities/{id}/members/{userId}/mute` | 禁言成员（owner/admin/moderator 或平台 operator；`durationSeconds` 1–2592000、`reason`；返回 `CommunitySanction`）（v5.2） |
| `DELETE /api/v1/communities/{id}/members/{userId}/mute` | 解除禁言（v5.2） |
| `POST /api/v1/communities/{id}/bans` | 封禁成员（owner/admin 或平台 operator；移出社区并禁止再次加入；返回 `CommunitySanction`）（v5.2） |
| `GET /api/v1/communities/{id}/bans` | 封禁/禁言列表（owner/admin/moderator 或平台 operator；创建时间倒序 keyset 分页，`?limit&cursor`）（v5.3） |
| `DELETE /api/v1/communities/{id}/bans/{userId}` | 解除封禁（v5.2） |
| `GET /api/v1/communities/{id}/works` | 社区作品（WorkSummary，`?kind=&q=&limit=&cursor=&feed=latest|pinned|featured`；`q` 在社区内按标题/正文搜索，feed=pinned/featured 按置顶/精选时间倒序）（v5.0/v5.1/v5.3） |
| `GET /api/v1/communities/{id}/announcements` | 社区公告列表（创建时间倒序，`?limit&cursor`）（v5.1） |
| `POST /api/v1/communities/{id}/announcements` | 发布公告（owner/admin 或平台 operator；标题 1–100、正文 ≤2000、`pinned`）（v5.1） |
| `PATCH /api/v1/communities/{id}/announcements/{announcementId}` | 编辑公告（owner/admin 或平台 operator，支持部分字段）（v5.1） |
| `DELETE /api/v1/communities/{id}/announcements/{announcementId}` | 删除公告（owner/admin 或平台 operator）（v5.1） |
| `POST /api/v1/communities/{id}/pins` | 置顶/精选本社区已发布作品（幂等；`kind: pin|feature`，置顶每社区最多 3 篇，超限 409 `pin_limit_reached`）（v5.1） |
| `DELETE /api/v1/communities/{id}/pins/{workId}?kind=` | 取消置顶/精选（`kind` 必填：pin / feature）（v5.1） |
| `GET /api/v1/communities/{id}/works/recommended` | 社区推荐（`?limit=` 默认 20 最多 50，热度 = 去重阅读 + 收藏 × 5）（v5.0） |
| `GET /api/v1/community/members` | 兼容别名（deprecated）：等价主社区成员（最近活跃倒序，排除自己；游客为默认社区 c1） |
| `GET /api/v1/community/works` | 兼容别名（deprecated）：主社区已发布作品（WorkSummary，不含正文），`?limit&cursor` 分页 |
| `GET /api/v1/community/works/recommended` | 兼容别名（deprecated）：主社区推荐（WorkSummary 带统计），最多 20 |
| `GET /api/v1/works/{id}` | 作品详情：作者、统计、我的收藏/点赞态；草稿仅作者可见 |
| `POST /api/v1/works` | 创建草稿（标题 1–100 字、正文 ≤20000 字；`kind` 支持 article / video / question / answer，回答必须带 `questionId`；可选 `communityId` 归属社区，默认主社区且必须是该社区成员） |
| `POST /api/v1/works/import` | 上传 Markdown / 纯文本生成草稿（首行标题 + 正文，≤256KB；可选 `cover` 图片、`coverColor`、`communityId`） |
| `POST /api/v1/media` | 上传图片（png/jpeg/webp/gif，默认 ≤5MB），返回 `{id,url,mime,size}` |
| `GET /api/v1/media/{id}` | 公开读取图片（长缓存） |
| `PATCH /api/v1/works/{id}` | 编辑自己的草稿；已发布返回 409 `work_locked` |
| `POST /api/v1/works/{id}/publish` | 发布草稿；重复发布 409 `already_published` |
| `POST /api/v1/works/{id}/unpublish` | 下架（published → draft，`publishedAt` 置空） |
| `DELETE /api/v1/works/{id}` | 软删除自己的作品，之后任何读取都 404 |
| `GET /api/v1/moderation/reports` | 举报列表（平台 moderator/operator 可看全部；社区 owner/admin/moderator 仅可看其管理的社区；`?status&communityId&limit&cursor`；含 `target` 目标摘要）（v3/v5.1/v5.3） |
| `POST /api/v1/moderation/reports/{id}/resolve` | 处理举报：`dismiss` / `delete_comment` / `delete_work`（按社区范围鉴权，v5.1） |
| `GET /api/v1/moderation/users` | 用户列表（需 `roles:manage`，支持 `?role=&limit=&cursor=`） |
| `PATCH /api/v1/moderation/users/{id}/role` | 修改用户角色（仅 operator，不能改自己） |
| `POST /api/v1/works/{id}/views` | 记录阅读：总阅读 +1，UV 同账号同天只计一次 |
| `PUT /api/v1/works/{id}/save` | 收藏幂等切换（需登录） |
| `PUT /api/v1/works/{id}/like` | 点赞幂等切换，游客 401 `like_requires_login` |
| `GET /api/v1/me/works` | 我的作品（WorkSummary，需登录）；`?status=published\|draft\|all` + `?limit&cursor` |
| `GET /api/v1/works/{id}/comments` | 评论：一级倒序 + 回复正序，游客可读；`?limit&cursor` 分页 |
| `POST /api/v1/works/{id}/comments` | 发表评论 / 回复（1–200 字；回复的回复归一到一级评论） |
| `DELETE /api/v1/comments/{id}` | 删除自己的评论；一级评论级联删除回复 |
| `PATCH /api/v1/comments/{id}` | 编辑自己的评论（1–200 字，写入 `editedAt`） |
| `PUT /api/v1/comments/{id}/like` | 评论点赞幂等切换，返回 `{ liked }` |
| `POST /api/v1/comments/{id}/reports` | 举报评论（同用户同评论仅一条待处理，409） |
| `GET /api/v1/works/{id}/answers` | 问题的已发布回答列表（WorkSummary，`?limit&cursor`，非问题 404） |
| `POST /api/v1/works/{id}/reports` | 举报作品（同用户同作品仅一条待处理，409） |
| `GET /api/v1/me` | 我的主页：资料 + 徽章预览（前 3）/ 墙（前 20）+ 统计 |
| `PATCH /api/v1/me` | 编辑资料：昵称 2–20、唯一、30 天限改一次；头像 8 色 |
| `GET /api/v1/users/{id}` | 第一印象：前 20 徽章 + 连接/反馈状态，游客可读 |
| `POST /api/v1/users/{id}/reactions` | 三档反馈（feel / want / pass），双向 feel/want 即连接 |
| `GET /api/v1/me/badges` | 我的徽章，影响力降序最多 20 |
| `GET /api/v1/badges/{grantId}` | 徽章详情：规则 + 证据作品 + 派发快照 |
| `GET /api/v1/activity` | 动态：已连接/互动过的人的作品与徽章事件，倒序；`?limit&cursor&communityId=` 分页与按社区过滤（v5.2） |
| `POST /api/v1/dev/simulate-reads` | 演示：模拟阅读（仅开发包） |
| `POST /api/v1/dev/advance-day` | 演示：触发 T+1 派发（仅开发包） |
| `POST /api/v1/dev/reset` | 演示：重置种子数据（仅开发包） |
| `POST /api/v1/dev/switch-user` | 演示：切换登录用户（仅开发包） |

`/dev/*` 采用双重开关：debug 构建自动包含，release 构建需 `--features dev-api` 编译，且运行期还需 `ENABLE_DEV_API=true`。release 二进制即使设了该环境变量也不会暴露这些路由。

## 社区经验与等级（v5.7）

社区成员在社区内的贡献自动累积经验并升级（D&D 5e 1–20 级阈值），升级自动发放/更新对应等级徽章（名称取社区等级配置，默认 `社区名称+lv+等级`）：

| 行为 | 经验 | 说明 |
| --- | --- | --- |
| 发布作品 | `+20` | 每篇作品一次；下架/删除不扣经验 |
| 作品获赞 | `+5` | 给作品作者；每个点赞者对该作品仅一次；排除自赞；点赞者与作者均须为当前社区成员 |
| 发表评论 | `+5` | 给评论作者；每条评论一次；作者须为当前社区成员 |
| 每日活跃 | `+10` | 社区成员当日首次发帖/评论/点赞（UTC 自然日一次） |

- 等级阈值（累计经验）：Lv1 0、Lv2 300、Lv3 900、Lv4 2700、Lv5 6500、Lv6 14000、Lv7 23000、Lv8 34000、Lv9 48000、Lv10 64000、Lv11 85000、Lv12 100000、Lv13 120000、Lv14 140000、Lv15 165000、Lv16 195000、Lv17 225000、Lv18 265000、Lv19 305000、Lv20 355000。
- 自动发徽章：首次获得经验或升级后，若成员尚无徽章或新等级高于当前徽章等级，自动发放/更新为当前等级徽章；手动授予更高等级不会被降级；撤销后下次经验事件会重新按当前等级自动发放。
- 经验流水按 `(社区, 成员, 类型, 事件id)` 幂等去重；成员退出/被移除/被封禁/账号注销时清理其该社区经验、经验流水与徽章。

## 环境要求

- Rust 1.85+（edition 2024；开发用 1.100）
- PostgreSQL 14+（开发用 15.7）

## 配置

| 环境变量 | 必填 | 默认 | 说明 |
| --- | --- | --- | --- |
| `DATABASE_URL` | ✅ | — | `postgres://user:pass@host:5432/feel` |
| `BIND_ADDR` | | `0.0.0.0:8080` | 监听地址 |
| `SMS_MOCK_CODE` | | `123456` | 重置密码的 mock 短信验证码（开发/演示用；生产接真实短信） |
| `TOKEN_TTL_DAYS` | | `30` | 会话 token 有效期 |
| `ENABLE_SCHEDULER` | | `true` | 是否启用进程内 T+1 派发任务 |
| `BADGE_DISPATCH_AT` | | `03:00` | T+1 派发时刻（UTC，`HH:MM`） |
| `RATE_LIMIT_PER_MINUTE` | | `120` | 每 token/IP 每分钟请求上限；`0` 关闭限流 |
| `UV_DAY_TZ` | | `UTC` | UV 归日时区（固定偏移，如 `+08:00`） |
| `OPERATOR_PHONES` | | 空 | 逗号分隔手机号，登录时提升为 `operator`（运营引导） |
| `MAX_COMMUNITIES_PER_USER` | | `3` | 每个用户最多拥有的社区数（创建社区上限，v5.1） |
| `MEDIA_DIR` | | `./data/media` | 上传图片存放目录 |
| `MEDIA_MAX_BYTES` | | `5242880` | 单张图片上限（字节） |
| `ENABLE_DEV_API` | | `false` | `/dev/*` 演示接口开关（M6 接入） |
| `RUST_LOG` | | `info,feel=debug` | 日志级别 |

## 运行

```sh
createdb feel
export DATABASE_URL=postgres://feel@127.0.0.1:5432/feel
cargo run
```

PowerShell：

```powershell
$env:DATABASE_URL = 'postgres://feel@127.0.0.1:5432/feel'
cargo run
```

启动时自动按顺序执行 `migrations/`（`sqlx::migrate!` 已编进二进制），不需要手动迁移。

写入演示数据（4 位用户、5 篇已发布作品、1 篇草稿；开发/演示用，会先清空业务数据）：

```sh
cargo run -- seed
```

冒烟：

```sh
curl http://127.0.0.1:8080/healthz
curl http://127.0.0.1:8080/api/v1/community/works/recommended
curl -X POST http://127.0.0.1:8080/api/v1/auth/login \
  -H 'Content-Type: application/json' -d '{"phone":"13800000001","password":"feel-demo-123456"}'
curl http://127.0.0.1:8080/api/v1/works/a1
curl -X POST http://127.0.0.1:8080/api/v1/works/a1/views -H 'Authorization: Bearer <token>'
```

## Docker 一键部署

前置：Docker Engine 或 Docker Desktop（含 compose v2）。

```sh
cp .env.example .env        # 按需改数据库密码与端口
docker compose up -d --build
curl http://127.0.0.1:8080/healthz
```

- `app`：多阶段构建（`rust:1-bookworm` 编译 → `debian:bookworm-slim` 运行），依赖层单独缓存，镜像内以 UID 10001 非 root 运行，自带 `HEALTHCHECK`
- `db`：`postgres:16-alpine`，数据在命名卷 `pgdata`，只在 compose 网络内可达
- 迁移在应用启动时自动执行，不需要单独的迁移步骤；`depends_on` + 健康检查保证 DB 就绪后才启动
- 常用命令：`docker compose logs -f app`、`docker compose ps`、`docker compose down`（保留数据）/ `docker compose down -v`（连数据一起删）

生产前至少修改 `.env` 里的 `POSTGRES_PASSWORD`，并确认 `ENABLE_DEV_API=false`。

若 Docker Hub 不可达（本机直连被墙时），把基础镜像换成可访问的镜像站，或在 Docker Desktop 的 Settings → Resources → Proxies 里配置代理后重新 `up`：

```sh
RUST_IMAGE=<镜像站>/rust:1-bookworm RUNTIME_IMAGE=<镜像站>/debian:bookworm-slim \
  docker compose up -d --build
```

crates.io 依赖默认走国内稀疏镜像 `sparse+https://rsproxy.cn/index/`（写入构建镜像的 `/usr/local/cargo/config.toml`，只影响 `docker build`，不影响本机 Cargo 配置）。可换成其他镜像或关闭：

```sh
# 换成清华源
CARGO_MIRROR=sparse+https://mirrors.tuna.tsinghua.edu.cn/crates.io-index/ docker compose up -d --build
# 使用官方源（海外构建）
CARGO_MIRROR= docker compose up -d --build
```

运行时镜像的 apt 源默认替换为清华镜像（`mirrors.tuna.tsinghua.edu.cn`）；可换其他镜像或置空使用官方源：

```sh
# 换成中科大源
APT_MIRROR=mirrors.ustc.edu.cn docker compose up -d --build
# 使用官方源（海外构建）
APT_MIRROR= docker compose up -d --build
```

## 测试

单元测试不需要数据库；集成测试需要一个可清空的 PostgreSQL 库（会 `TRUNCATE users CASCADE`）：

```sh
export TEST_DATABASE_URL=postgres://feel@127.0.0.1:5432/feel_test
cargo test
```

未设置 `TEST_DATABASE_URL` 时集成测试打印提示并跳过。

当前：40 个单元测试 + 148 个集成测试（`tests/m1.rs`~`m6.rs`、`publish.rs`、`p1.rs`、`v2.rs`、`v3.rs`、`v4.rs`、`refresh.rs`、`account_delete.rs`、`media.rs`、`rbac.rs`、`qa.rs`、`storage.rs`、`password.rs`、`communities.rs`、`community_v2.rs`、`community_v3.rs`、`community_v4.rs`、`community_v5.rs`、`community_v6.rs`、`community_v7.rs`、`community_v8.rs`），`cargo clippy --all-targets` 无告警。

## 契约测试（schemathesis）

契约子模块 `docs/feel-contracts` 包含 v5.7.0（commit `121b6d4`），直接对仓库里的 `openapi.yaml` 跑：

```sh
cargo run -- seed
ENABLE_DEV_API=true ENABLE_SCHEDULER=false RATE_LIMIT_PER_MINUTE=0 BIND_ADDR=127.0.0.1:8080 cargo run

bash scripts/contract-test.sh        # Windows: .\scripts\contract-test.ps1
```

契约测试必须关掉限流（`RATE_LIMIT_PER_MINUTE=0`），否则几百个用例会触发 429。

覆盖全部 23 个路径：用生成的测试数据请求真实服务，校验状态码、响应 schema 与文档一致性。
实测多组随机种子均 0 失败；`-w 1` 是必须的（并发会与 `/dev/reset` 互相干扰）。

CI（[.github/workflows/ci.yml](.github/workflows/ci.yml)）有两个 job：`fmt · clippy · test` 与 `契约测试（schemathesis）`，
后者在 Postgres service 上构建、seed、启动服务后跑契约测试。

## 目录

```
src/
├── main.rs        # 启动（含 seed 子命令）：配置、连接池、迁移、路由、优雅关闭
├── config.rs      # 环境变量配置
├── db.rs          # 连接池与迁移
├── error.rs       # ApiError → { code, message }
├── seed.rs        # 演示数据（feel seed 与集成测试共用）
├── auth/          # token 签发校验、AuthUser / MaybeUser 提取器
├── users/         # 用户读取、登录自动建号（A-01）
├── works/         # 作品列表/详情、UV、收藏、点赞
│   └── handler.rs # 作品相关 HTTP handler
├── comments/      # 两级评论、删除级联、计数回填
│   └── handler.rs # 评论相关 HTTP handler
├── reactions/     # 三档反馈、连接判定、第一印象
├── badges/        # 徽章读取、详情（T+1 派发在 jobs）
├── jobs/          # T+1 派发任务与进程内调度
│   ├── badge_dispatch.rs
│   └── scheduler.rs
├── activity/      # 动态流（作品发布 + 徽章派发事件）
├── dev/           # `/dev/*` 演示接口（编译期 + 运行期双开关）
├── users/         # 用户读取、登录建号、资料编辑、统计
│   └── handler.rs # /me 相关 HTTP handler
└── api/           # 路由、DTO、时间序列化、错误体中间件
migrations/        # 0001_init.sql：完整数据模型
tests/common/      # 测试共用工具（建库、清库、HTTP 调用）
tests/m1.rs        # 会话 / 登录 / 登出
tests/m2.rs        # 社区列表 / 推荐 / 详情 / UV / 收藏 / 点赞
tests/m3.rs        # 评论：排序 / 归一化 / 校验 / 级联删除 / 计数
tests/m4.rs        # 我的主页 / 资料编辑 / 第一印象 / 反馈与连接
tests/m5.rs        # 徽章详情 / 我的徽章 / T+1 派发幂等与快照
tests/m6.rs        # 动态流（相关人 / 排序 / 上限）与 dev 接口
tests/publish.rs   # 发布链路（创建草稿 / 编辑 / 发布 / 限流）
tests/p1.rs        # 草稿列表 / keyset 分页 / 计数核对 / UV 日界
tests/v2.rs        # WorkSummary（列表摘要 + 统计）
tests/v3.rs        # 评论点赞/编辑/举报、作品下架/删除、举报审核
tests/v4.rs        # 用户角色体系、作品举报、角色变更
tests/refresh.rs   # token 刷新（轮换 / 过期 / 并发 / 登出）
tests/account_delete.rs # 用户注销（匿名化 / 作品隐藏 / 手机号重注册）
tests/media.rs     # 图片上传/读取、Markdown 导入、封面引用上传文件
tests/rbac.rs      # 角色权限映射、用户列表、权限即时生效
tests/qa.rs        # 问答（question/answer 作品、questionId、回答列表与级联删除）
tests/storage.rs   # 方案 B 存储约束（扩展表与 kind 一致、时长>0、回答指向问题）
tests/password.rs  # 密码注册/登录（Argon2id 哈希、密码规则、演示账号）
tests/communities.rs # 社区维度（详情/成员/加入退出/角色/社区作品与归属、回答同社区）
tests/community_v2.rs # 社区迭代 2（列表/创建/编辑、公告、置顶精选与 feed、举报按社区审核）
tests/community_v3.rs # 社区迭代 3（成员移除/转让 owner、封禁禁言、社区统计、动态按社区过滤）
tests/community_v4.rs # 社区迭代 4（归档、处分列表、举报目标摘要、社区内搜索）
tests/community_v5.rs # 社区迭代 5（成员/作品排行、社区推荐发现页）
tests/community_v6.rs # 社区迭代 6（排行榜时间窗口 all/7d/30d）
tests/community_v7.rs # 社区自定义等级徽章（D&D 1–20 级名称配置、成员授予/撤销与清理）
tests/community_v8.rs # 社区贡献经验（发帖/获赞/评论/活跃自动累积、升级自动发徽章、清理）
Dockerfile         # 多阶段构建（依赖层缓存、非 root、健康检查）
compose.yaml       # app + postgres 一键部署
scripts/           # 契约测试入口（sh / ps1）
```

## 本地一次性数据库（可选）

不想动系统里已有的 PostgreSQL，可以在仓库内起一个用完即弃的实例（`.dev/` 已在 `.gitignore` 中）：

```powershell
$pg = 'C:\Program Files\PostgreSQL\15\bin'
& "$pg\initdb.exe" -D .dev\pgdata -U feel -A trust -E UTF8
& "$pg\postgres.exe" -D .dev\pgdata -p 55432        # 前台运行，Ctrl+C 停止
& "$pg\createdb.exe" -h 127.0.0.1 -p 55432 -U feel feel
& "$pg\createdb.exe" -h 127.0.0.1 -p 55432 -U feel feel_test
```

对应 `DATABASE_URL=postgres://feel@127.0.0.1:55432/feel`。

## 已知契约缺口

实现过程中发现的契约问题（G-01…G-14）与默认实现记录在设计文档 §12，确认后回写 `docs/feel-contracts`。

## 文档

- [docs/README.md](docs/README.md)：文档目录
- [docs/design/system-design.md](docs/design/system-design.md)：服务端工程设计
- [docs/feel-contracts](docs/feel-contracts)：接口契约子模块

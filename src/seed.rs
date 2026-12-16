//! 演示数据：`feel seed` 命令与集成测试共用（M6 的 `/dev/reset` 也会复用）。

use sqlx::PgPool;
use time::{Duration, OffsetDateTime};

use crate::works::{WorkKind, WorkStatus};

pub const COMMUNITY_ID: &str = "c1";

/// 演示账号（u1–u4）的统一登录密码（开发演示用，见 README）。
pub const DEMO_PASSWORD: &str = "feel-demo-123456";

/// 第二个演示社区（用于多社区隔离测试）。
pub const COMMUNITY_C2_ID: &str = "c2";

struct DemoCommunity {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    avatar_color: &'static str,
    rules: &'static str,
}

const DEMO_COMMUNITIES: &[DemoCommunity] = &[
    DemoCommunity {
        id: COMMUNITY_ID,
        name: "Feel 社区",
        description: "Feel 社区：记录日常、分享作品与问答。",
        avatar_color: "#FDE68A",
        rules: "友善交流，尊重每一位成员。",
    },
    DemoCommunity {
        id: COMMUNITY_C2_ID,
        name: "城市漫步",
        description: "用脚步丈量城市，记录街角与日常。",
        avatar_color: "#86EFAC",
        rules: "分享真实体验，不发布广告。",
    },
];

/// 演示社区成员关系：(社区, 用户, 社区角色)。
const DEMO_MEMBERS: &[(&str, &str, &str)] = &[
    (COMMUNITY_ID, "u1", "owner"),
    (COMMUNITY_ID, "u2", "moderator"),
    (COMMUNITY_ID, "u3", "member"),
    (COMMUNITY_ID, "u4", "member"),
    (COMMUNITY_C2_ID, "u3", "owner"),
    (COMMUNITY_C2_ID, "u4", "member"),
];

struct DemoUser {
    id: &'static str,
    nickname: &'static str,
    initial: &'static str,
    color: &'static str,
    phone: &'static str,
    last_active_ago: Duration,
}

const DEMO_USERS: &[DemoUser] = &[
    DemoUser {
        id: "u1",
        nickname: "林间",
        initial: "林",
        color: "#F97316",
        phone: "13800000001",
        last_active_ago: Duration::minutes(5),
    },
    DemoUser {
        id: "u2",
        nickname: "阿岚",
        initial: "阿",
        color: "#8B5CF6",
        phone: "13800000002",
        last_active_ago: Duration::hours(2),
    },
    DemoUser {
        id: "u3",
        nickname: "河边的猫",
        initial: "河",
        color: "#10B981",
        phone: "13800000003",
        last_active_ago: Duration::days(1),
    },
    DemoUser {
        id: "u4",
        nickname: "小满",
        initial: "小",
        color: "#EC4899",
        phone: "13800000004",
        last_active_ago: Duration::days(3),
    },
];

struct DemoWork {
    id: &'static str,
    author: &'static str,
    title: &'static str,
    body: &'static str,
    kind: WorkKind,
    status: WorkStatus,
    cover_color: &'static str,
    cover_url: Option<&'static str>,
    duration_seconds: Option<i32>,
    published_ago: Option<Duration>,
    views: i64,
    unique_views: i64,
}

const DEMO_WORKS: &[DemoWork] = &[
    DemoWork {
        id: "a1",
        author: "u1",
        title: "把日子过成一张明信片",
        body: "周末把旧相机翻出来，沿着河堤走了两个小时。\n\n拍到第三卷的时候忽然明白：所谓松弛，大概就是把注意力放回眼前。",
        kind: WorkKind::Article,
        status: WorkStatus::Published,
        cover_color: "#FDE68A",
        cover_url: None,
        duration_seconds: None,
        published_ago: Some(Duration::hours(6)),
        views: 120,
        unique_views: 80,
    },
    DemoWork {
        id: "a2",
        author: "u2",
        title: "凌晨四点的菜市场",
        body: "第一次跟着摊主进了批发市场。灯是冷白的，人是热的。",
        kind: WorkKind::Article,
        status: WorkStatus::Published,
        cover_color: "#FCA5A5",
        cover_url: None,
        duration_seconds: None,
        published_ago: Some(Duration::days(1)),
        views: 90,
        unique_views: 60,
    },
    DemoWork {
        id: "v1",
        author: "u3",
        title: "在山里住了一个月",
        body: "没有信号的三十天，记录了一些风声和火塘。",
        kind: WorkKind::Video,
        status: WorkStatus::Published,
        cover_color: "#86EFAC",
        cover_url: None,
        duration_seconds: Some(620),
        published_ago: Some(Duration::days(2)),
        views: 60,
        unique_views: 40,
    },
    DemoWork {
        id: "a3",
        author: "u1",
        title: "写给三十年后的自己",
        body: "如果那时候还能认出这行字，就说明我们都还过得不错。",
        kind: WorkKind::Article,
        status: WorkStatus::Published,
        cover_color: "#BFDBFE",
        cover_url: None,
        duration_seconds: None,
        published_ago: Some(Duration::days(3)),
        views: 30,
        unique_views: 20,
    },
    DemoWork {
        id: "v2",
        author: "u4",
        title: "街角的手风琴",
        body: "下班路上遇到的老人，拉了一首没人点名的曲子。",
        kind: WorkKind::Video,
        status: WorkStatus::Published,
        cover_color: "#C4B5FD",
        cover_url: None,
        duration_seconds: Some(245),
        published_ago: Some(Duration::hours(12)),
        views: 200,
        unique_views: 150,
    },
    DemoWork {
        id: "a4",
        author: "u2",
        title: "还没写完的草稿",
        body: "（草稿，不应该出现在任何列表里）",
        kind: WorkKind::Article,
        status: WorkStatus::Draft,
        cover_color: "#E5E7EB",
        cover_url: None,
        duration_seconds: None,
        published_ago: None,
        views: 0,
        unique_views: 0,
    },
];

/// c2（城市漫步）的演示作品：与 c1 内容隔离。
const DEMO_C2_WORKS: &[DemoWork] = &[
    DemoWork {
        id: "b1",
        author: "u3",
        title: "城市漫步的第一条路线",
        body: "从旧码头出发，穿过三条巷子，最后停在河边的长椅上。",
        kind: WorkKind::Article,
        status: WorkStatus::Published,
        cover_color: "#86EFAC",
        cover_url: None,
        duration_seconds: None,
        published_ago: Some(Duration::hours(9)),
        views: 25,
        unique_views: 15,
    },
    DemoWork {
        id: "b2",
        author: "u4",
        title: "你最喜欢城市里的哪个角落？",
        body: "想收集一些不太显眼但值得停留的小地方。",
        kind: WorkKind::Question,
        status: WorkStatus::Published,
        cover_color: "#FDE68A",
        cover_url: None,
        duration_seconds: None,
        published_ago: Some(Duration::hours(10)),
        views: 10,
        unique_views: 5,
    },
];

/// 演示用的收藏 / 点赞关系：(作品, 用户)。
const DEMO_SAVES: &[(&str, &str)] = &[
    ("a1", "u2"),
    ("a1", "u3"),
    ("a2", "u1"),
    ("v1", "u1"),
    ("v1", "u2"),
    ("v2", "u1"),
];
const DEMO_LIKES: &[(&str, &str)] = &[
    ("a1", "u2"),
    ("a1", "u3"),
    ("a1", "u4"),
    ("a2", "u1"),
    ("v1", "u1"),
    ("v1", "u2"),
    ("v1", "u3"),
    ("v2", "u2"),
    ("v2", "u4"),
    ("a3", "u1"),
];

/// 演示徽章规则：维度阈值与影响力（运营设定的固定配置）。
struct DemoRule {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    dimension: &'static str,
    threshold: i32,
    influence: i32,
}

const DEMO_RULES: &[DemoRule] = &[
    DemoRule {
        id: "r-views-50",
        name: "初见",
        description: "作品被 50 人读到",
        dimension: "views",
        threshold: 50,
        influence: 30,
    },
    DemoRule {
        id: "r-views-100",
        name: "百人共读",
        description: "作品被 100 人读到",
        dimension: "views",
        threshold: 100,
        influence: 60,
    },
    DemoRule {
        id: "r-views-150",
        name: "更远的地方",
        description: "作品被 150 人读到",
        dimension: "views",
        threshold: 150,
        influence: 90,
    },
    DemoRule {
        id: "r-saves-1",
        name: "第一份收藏",
        description: "作品第一次被收藏",
        dimension: "saves",
        threshold: 1,
        influence: 10,
    },
];

/// 演示派发记录（与作品统计一致的快照）：u4 有 4 枚，用于验证 preview/wall。
struct DemoGrant {
    id: &'static str,
    rule: &'static str,
    user: &'static str,
    work: &'static str,
    views: i64,
    unique_views: i64,
    saved_by: i32,
    ago: Duration,
}

const DEMO_GRANTS: &[DemoGrant] = &[
    DemoGrant {
        id: "grant-1",
        rule: "r-views-50",
        user: "u1",
        work: "a1",
        views: 120,
        unique_views: 80,
        saved_by: 2,
        ago: Duration::days(2),
    },
    DemoGrant {
        id: "grant-2",
        rule: "r-saves-1",
        user: "u1",
        work: "a1",
        views: 120,
        unique_views: 80,
        saved_by: 2,
        ago: Duration::days(2),
    },
    DemoGrant {
        id: "grant-3",
        rule: "r-views-50",
        user: "u2",
        work: "a2",
        views: 90,
        unique_views: 60,
        saved_by: 1,
        ago: Duration::days(1),
    },
    DemoGrant {
        id: "grant-4",
        rule: "r-saves-1",
        user: "u2",
        work: "a2",
        views: 90,
        unique_views: 60,
        saved_by: 1,
        ago: Duration::days(1),
    },
    DemoGrant {
        id: "grant-5",
        rule: "r-saves-1",
        user: "u3",
        work: "v1",
        views: 60,
        unique_views: 40,
        saved_by: 2,
        ago: Duration::days(1),
    },
    DemoGrant {
        id: "grant-6",
        rule: "r-views-50",
        user: "u4",
        work: "v2",
        views: 200,
        unique_views: 150,
        saved_by: 1,
        ago: Duration::hours(12),
    },
    DemoGrant {
        id: "grant-7",
        rule: "r-views-100",
        user: "u4",
        work: "v2",
        views: 200,
        unique_views: 150,
        saved_by: 1,
        ago: Duration::hours(12),
    },
    DemoGrant {
        id: "grant-8",
        rule: "r-views-150",
        user: "u4",
        work: "v2",
        views: 200,
        unique_views: 150,
        saved_by: 1,
        ago: Duration::hours(12),
    },
    DemoGrant {
        id: "grant-9",
        rule: "r-saves-1",
        user: "u4",
        work: "v2",
        views: 200,
        unique_views: 150,
        saved_by: 1,
        ago: Duration::hours(12),
    },
];

struct DemoComment {
    id: &'static str,
    work: &'static str,
    author: &'static str,
    parent: Option<&'static str>,
    reply_to_user: Option<&'static str>,
    reply_to_nickname: Option<&'static str>,
    body: &'static str,
    ago: Duration,
}

/// 演示评论：a1 上有两条一级评论，其中 c1 带两条回复（含「回复 @林间」）。
const DEMO_COMMENTS: &[DemoComment] = &[
    DemoComment {
        id: "c1",
        work: "a1",
        author: "u2",
        parent: None,
        reply_to_user: None,
        reply_to_nickname: None,
        body: "这篇看得我也想去河边走走。",
        ago: Duration::hours(5),
    },
    DemoComment {
        id: "c2",
        work: "a1",
        author: "u3",
        parent: None,
        reply_to_user: None,
        reply_to_nickname: None,
        body: "第三卷的光线很妙，学到了。",
        ago: Duration::hours(3),
    },
    DemoComment {
        id: "c3",
        work: "a1",
        author: "u1",
        parent: Some("c1"),
        reply_to_user: None,
        reply_to_nickname: None,
        body: "下次一起去，我带相机。",
        ago: Duration::hours(4),
    },
    DemoComment {
        id: "c4",
        work: "a1",
        author: "u2",
        parent: Some("c1"),
        reply_to_user: Some("u1"),
        reply_to_nickname: Some("林间"),
        body: "好啊，等天暖一点。",
        ago: Duration::hours(2),
    },
];

/// 清空业务数据（保留表结构与迁移记录），供 `feel seed` 与测试使用。
pub async fn reset(pool: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::query("TRUNCATE users CASCADE").execute(pool).await?;
    sqlx::query("TRUNCATE badge_rules CASCADE")
        .execute(pool)
        .await?;
    sqlx::query("TRUNCATE communities CASCADE")
        .execute(pool)
        .await?;
    for community in DEMO_COMMUNITIES {
        sqlx::query(
            "INSERT INTO communities (id, name, description, avatar_color, rules, status) \
             VALUES ($1, $2, $3, $4, $5, 'active') ON CONFLICT (id) DO NOTHING",
        )
        .bind(community.id)
        .bind(community.name)
        .bind(community.description)
        .bind(community.avatar_color)
        .bind(community.rules)
        .execute(pool)
        .await?;
    }
    Ok(())
}

/// 写入演示数据（幂等：固定 ID + ON CONFLICT DO NOTHING）。
pub async fn demo_dataset(pool: &PgPool) -> Result<(), sqlx::Error> {
    let now = OffsetDateTime::now_utc();
    let mut tx = pool.begin().await?;

    for community in DEMO_COMMUNITIES {
        sqlx::query(
            "INSERT INTO communities (id, name, description, avatar_color, rules, status) \
             VALUES ($1, $2, $3, $4, $5, 'active') ON CONFLICT (id) DO NOTHING",
        )
        .bind(community.id)
        .bind(community.name)
        .bind(community.description)
        .bind(community.avatar_color)
        .bind(community.rules)
        .execute(&mut *tx)
        .await?;
    }

    for rule in DEMO_RULES {
        sqlx::query(
            "INSERT INTO badge_rules (id, name, description, dimension, threshold, influence) \
             VALUES ($1, $2, $3, $4::badge_dimension, $5, $6) ON CONFLICT (id) DO NOTHING",
        )
        .bind(rule.id)
        .bind(rule.name)
        .bind(rule.description)
        .bind(rule.dimension)
        .bind(rule.threshold)
        .bind(rule.influence)
        .execute(&mut *tx)
        .await?;
    }
    let demo_password_hash = crate::auth::password::hash_password(DEMO_PASSWORD)
        .map_err(|error| sqlx::Error::Protocol(error.to_string()))?;

    for user in DEMO_USERS {
        sqlx::query(
            "INSERT INTO users (id, nickname, initial, avatar_color, community_id, last_active_at, \
                                password_hash) \
             VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT (id) DO NOTHING",
        )
        .bind(user.id)
        .bind(user.nickname)
        .bind(user.initial)
        .bind(user.color)
        .bind(COMMUNITY_ID)
        .bind(now - user.last_active_ago)
        .bind(&demo_password_hash)
        .execute(&mut *tx)
        .await?;

        sqlx::query(
            "INSERT INTO user_identities (user_id, phone) VALUES ($1, $2) \
             ON CONFLICT (user_id) DO NOTHING",
        )
        .bind(user.id)
        .bind(user.phone)
        .execute(&mut *tx)
        .await?;
    }

    // 演示社区成员关系
    for (community_id, user_id, role) in DEMO_MEMBERS {
        sqlx::query(
            "INSERT INTO community_members (community_id, user_id, role, joined_at) \
             VALUES ($1, $2, $3::community_role, now()) ON CONFLICT (community_id, user_id) DO NOTHING",
        )
        .bind(community_id)
        .bind(user_id)
        .bind(role)
        .execute(&mut *tx)
        .await?;
    }

    // 演示角色：u1 运营、u2 社区管理员
    sqlx::query("UPDATE users SET role = 'operator' WHERE id = 'u1'")
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE users SET role = 'moderator' WHERE id = 'u2'")
        .execute(&mut *tx)
        .await?;

    let all_works = DEMO_WORKS
        .iter()
        .map(|work| (COMMUNITY_ID, work))
        .chain(DEMO_C2_WORKS.iter().map(|work| (COMMUNITY_C2_ID, work)));
    for (community_id, work) in all_works {
        let published_at = work.published_ago.map(|ago| now - ago);
        sqlx::query(
            "INSERT INTO works (id, author_id, community_id, title, body, kind, status, \
                                cover_color, cover_url, published_at, updated_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11) \
             ON CONFLICT (id) DO NOTHING",
        )
        .bind(work.id)
        .bind(work.author)
        .bind(community_id)
        .bind(work.title)
        .bind(work.body)
        .bind(work.kind)
        .bind(work.status)
        .bind(work.cover_color)
        .bind(work.cover_url)
        .bind(published_at)
        .bind(published_at.unwrap_or(now))
        .execute(&mut *tx)
        .await?;

        // 视频时长写入扩展表（works 基表不再有该列）
        if work.kind == WorkKind::Video
            && let Some(seconds) = work.duration_seconds
        {
            sqlx::query(
                "INSERT INTO work_videos (work_id, duration_seconds) VALUES ($1, $2) \
                 ON CONFLICT (work_id) DO NOTHING",
            )
            .bind(work.id)
            .bind(seconds)
            .execute(&mut *tx)
            .await?;
        }

        sqlx::query(
            "INSERT INTO article_stats (article_id, views, unique_views) VALUES ($1, $2, $3) \
             ON CONFLICT (article_id) DO NOTHING",
        )
        .bind(work.id)
        .bind(work.views)
        .bind(work.unique_views)
        .execute(&mut *tx)
        .await?;
    }

    for grant in DEMO_GRANTS {
        sqlx::query(
            "INSERT INTO grants (id, rule_id, user_id, work_id, snapshot_views, \
                                 snapshot_unique_views, snapshot_saved_by, awarded_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8) ON CONFLICT (id) DO NOTHING",
        )
        .bind(grant.id)
        .bind(grant.rule)
        .bind(grant.user)
        .bind(grant.work)
        .bind(grant.views)
        .bind(grant.unique_views)
        .bind(grant.saved_by)
        .bind(now - grant.ago)
        .execute(&mut *tx)
        .await?;
    }

    for (work_id, user_id) in DEMO_SAVES {
        sqlx::query(
            "INSERT INTO work_saves (work_id, user_id) VALUES ($1, $2) \
             ON CONFLICT (work_id, user_id) DO NOTHING",
        )
        .bind(work_id)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    }

    for (work_id, user_id) in DEMO_LIKES {
        sqlx::query(
            "INSERT INTO work_likes (work_id, user_id) VALUES ($1, $2) \
             ON CONFLICT (work_id, user_id) DO NOTHING",
        )
        .bind(work_id)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    }

    // 计数字段以明细为准，避免演示数据自相矛盾
    sqlx::query(
        "UPDATE article_stats s SET \
             saved_by = (SELECT count(*) FROM work_saves w WHERE w.work_id = s.article_id), \
             likes    = (SELECT count(*) FROM work_likes w WHERE w.work_id = s.article_id)",
    )
    .execute(&mut *tx)
    .await?;

    for comment in DEMO_COMMENTS {
        sqlx::query(
            "INSERT INTO comments (id, work_id, author_id, parent_id, reply_to_user_id, \
                                   reply_to_nickname, body, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8) ON CONFLICT (id) DO NOTHING",
        )
        .bind(comment.id)
        .bind(comment.work)
        .bind(comment.author)
        .bind(comment.parent)
        .bind(comment.reply_to_user)
        .bind(comment.reply_to_nickname)
        .bind(comment.body)
        .bind(now - comment.ago)
        .execute(&mut *tx)
        .await?;
    }

    // 评论计数同样按明细回填
    sqlx::query(
        "UPDATE users u SET \
             comment_count = (SELECT count(*)::integer FROM comments c WHERE c.author_id = u.id), \
             replies_received = ( \
                 SELECT count(*)::integer FROM comments r \
                 JOIN comments root ON r.parent_id = root.id \
                 WHERE root.author_id = u.id \
             )",
    )
    .execute(&mut *tx)
    .await?;

    tx.commit().await
}

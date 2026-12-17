//! 作品领域：读取、列表排序、UV、收藏与点赞。
//!
//! 排序与计数口径见 `docs/design/system-design.md` §5.2、§5.3、§5.6；
//! 契约字段见 `docs/feel-contracts/openapi.yaml`。

use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;

use crate::api::dto::{ArticleStats, Work, WorkView};
use crate::error::ApiError;
use crate::users;

pub mod handler;

/// 社区代表作列表上限（契约没有上限参数，A-06）。
pub const COMMUNITY_LIMIT: i64 = 50;
/// 推荐列表上限（契约：最多 20）。
pub const RECOMMENDED_LIMIT: i64 = 20;
/// 我的作品上限。
pub const MY_WORKS_LIMIT: i64 = 100;
/// 发布链路校验上限（契约 v1.2）。
pub const TITLE_MAX_CHARS: usize = 100;
pub const BODY_MAX_CHARS: usize = 20_000;
pub const COVER_COLOR_MAX_CHARS: usize = 32;
pub const COVER_URL_MAX_CHARS: usize = 2048;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "work_kind", rename_all = "lowercase")]
pub enum WorkKind {
    Article,
    Video,
    Question,
    Answer,
}

impl WorkKind {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "article" => Some(Self::Article),
            "video" => Some(Self::Video),
            "question" => Some(Self::Question),
            "answer" => Some(Self::Answer),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "work_status", rename_all = "lowercase")]
pub enum WorkStatus {
    Draft,
    Published,
}

#[derive(Debug, Clone, FromRow)]
pub struct WorkRow {
    pub id: String,
    pub author_id: String,
    pub community_id: String,
    pub title: String,
    pub body: String,
    pub status: WorkStatus,
    pub published_at: Option<OffsetDateTime>,
    pub updated_at: OffsetDateTime,
    pub kind: WorkKind,
    pub cover_color: String,
    pub cover_url: Option<String>,
    pub duration_seconds: Option<i32>,
    pub question_id: Option<String>,
}

/// 列表摘要长度（契约 v2.0：正文前 60 字）。
pub const EXCERPT_CHARS: usize = 60;

/// 列表摘要：换行折叠为空格，按 Unicode 标量截断。
pub fn excerpt(body: &str) -> String {
    let normalized: String = body
        .chars()
        .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
        .collect();
    normalized.trim().chars().take(EXCERPT_CHARS).collect()
}

/// 列表查询行：作品 + 统计（v2.0 列表直接带统计）。
#[derive(Debug, Clone, FromRow)]
pub struct WorkWithStats {
    #[sqlx(flatten)]
    pub work: WorkRow,
    pub views: i64,
    pub unique_views: i64,
    pub saved_by: i32,
    pub likes: i32,
}

impl From<WorkRow> for Work {
    fn from(row: WorkRow) -> Self {
        Self {
            id: row.id,
            author_id: row.author_id,
            community_id: row.community_id,
            title: row.title,
            body: row.body,
            status: row.status,
            published_at: row.published_at,
            updated_at: row.updated_at,
            kind: row.kind,
            cover_color: row.cover_color,
            cover_url: row.cover_url,
            duration_seconds: row.duration_seconds,
            question_id: row.question_id,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct StatsRow {
    pub article_id: String,
    pub views: i64,
    pub unique_views: i64,
    pub saved_by: i32,
    pub likes: i32,
}

impl From<StatsRow> for ArticleStats {
    fn from(row: StatsRow) -> Self {
        Self {
            article_id: row.article_id,
            views: row.views,
            unique_views: row.unique_views,
            saved_by: row.saved_by,
            likes: row.likes,
        }
    }
}

pub async fn find_work(pool: &PgPool, id: &str) -> Result<Option<WorkRow>, sqlx::Error> {
    sqlx::query_as::<_, WorkRow>(
        "SELECT w.*, v.duration_seconds, a.question_id \
         FROM works w \
         LEFT JOIN work_videos v ON v.work_id = w.id \
         LEFT JOIN work_answers a ON a.work_id = w.id \
         WHERE w.id = $1 AND w.deleted_at IS NULL",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
}

/// 统计、评论等写入只作用于已发布作品：草稿对他人的操作按不存在处理。
pub async fn require_published(pool: &PgPool, id: &str) -> Result<(), crate::error::ApiError> {
    match find_work(pool, id).await? {
        Some(work) if work.status == WorkStatus::Published => Ok(()),
        _ => Err(crate::error::ApiError::NotFound),
    }
}

/// 作品详情：草稿仅作者本人可见（A-03），其他人按不存在处理。
pub async fn work_view(
    pool: &PgPool,
    id: &str,
    viewer: Option<&str>,
) -> Result<Option<WorkView>, sqlx::Error> {
    let Some(work) = find_work(pool, id).await? else {
        return Ok(None);
    };
    if work.status == WorkStatus::Draft && viewer != Some(work.author_id.as_str()) {
        return Ok(None);
    }

    let Some(author) = users::find_by_id(pool, &work.author_id).await? else {
        return Ok(None);
    };
    let stats = match stats_for(pool, &work.id).await? {
        Some(stats) => stats.into(),
        None => ArticleStats {
            article_id: work.id.clone(),
            views: 0,
            unique_views: 0,
            saved_by: 0,
            likes: 0,
        },
    };
    let (saved, liked) = match viewer {
        Some(user_id) => (
            is_saved(pool, &work.id, user_id).await?,
            is_liked(pool, &work.id, user_id).await?,
        ),
        None => (false, false),
    };
    let community_name = community_name(pool, &work.community_id)
        .await?
        .unwrap_or_default();

    Ok(Some(WorkView {
        article: work.into(),
        author: author.into_dto(),
        stats,
        saved,
        liked,
        community_name,
    }))
}

pub async fn stats_for(pool: &PgPool, work_id: &str) -> Result<Option<StatsRow>, sqlx::Error> {
    sqlx::query_as::<_, StatsRow>("SELECT * FROM article_stats WHERE article_id = $1")
        .bind(work_id)
        .fetch_optional(pool)
        .await
}

pub async fn community_name(
    pool: &PgPool,
    community_id: &str,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar::<_, String>("SELECT name FROM communities WHERE id = $1")
        .bind(community_id)
        .fetch_optional(pool)
        .await
}

pub async fn is_saved(pool: &PgPool, work_id: &str, user_id: &str) -> Result<bool, sqlx::Error> {
    let found = sqlx::query_scalar::<_, i32>(
        "SELECT 1 FROM work_saves WHERE work_id = $1 AND user_id = $2",
    )
    .bind(work_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?;
    Ok(found.is_some())
}

pub async fn is_liked(pool: &PgPool, work_id: &str, user_id: &str) -> Result<bool, sqlx::Error> {
    let found = sqlx::query_scalar::<_, i32>(
        "SELECT 1 FROM work_likes WHERE work_id = $1 AND user_id = $2",
    )
    .bind(work_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?;
    Ok(found.is_some())
}

/// 社区代表作：已发布、按发布时间倒序（keyset 分页）。
pub async fn published_works(
    pool: &PgPool,
    community_id: &str,
    kind: Option<WorkKind>,
    query: Option<&str>,
    limit: Option<i64>,
    before: Option<(&OffsetDateTime, &str)>,
) -> Result<Vec<WorkWithStats>, sqlx::Error> {
    let (at, id) = match before {
        Some((at, id)) => (Some(*at), Some(id)),
        None => (None, None),
    };
    sqlx::query_as::<_, WorkWithStats>(
        "SELECT w.*, v.duration_seconds, a.question_id, \
                COALESCE(s.views, 0) AS views, \
                COALESCE(s.unique_views, 0) AS unique_views, \
                COALESCE(s.saved_by, 0) AS saved_by, \
                COALESCE(s.likes, 0) AS likes \
         FROM works w \
         LEFT JOIN work_videos v ON v.work_id = w.id \
         LEFT JOIN work_answers a ON a.work_id = w.id \
         LEFT JOIN article_stats s ON s.article_id = w.id \
         WHERE w.status = 'published' AND w.deleted_at IS NULL \
           AND w.community_id = $1 \
           AND ($2::work_kind IS NULL OR w.kind = $2) \
           AND ($3::timestamptz IS NULL OR (w.published_at, w.id) < ($3, $4::text)) \
           AND ($5::text IS NULL OR position(lower($5) in lower(w.title || ' ' || w.body)) > 0) \
         ORDER BY w.published_at DESC, w.id DESC \
         LIMIT $6",
    )
    .bind(community_id)
    .bind(kind)
    .bind(at)
    .bind(id)
    .bind(query)
    .bind(limit)
    .fetch_all(pool)
    .await
}

/// 解析「社区代表作」的游标：作品 id → 发布时间；不存在返回 `None`（按没有更多数据处理）。
pub async fn cursor_time_published(
    pool: &PgPool,
    work_id: &str,
) -> Result<Option<OffsetDateTime>, sqlx::Error> {
    sqlx::query_scalar::<_, OffsetDateTime>(
        "SELECT published_at FROM works WHERE id = $1 AND status = 'published' AND deleted_at IS NULL",
    )
    .bind(work_id)
    .fetch_optional(pool)
    .await
}

/// 问题的已发布回答：按发布时间倒序（keyset 分页）。
/// 问题不存在、已删除或不是 question 类型时返回 404。
pub async fn question_answers(
    pool: &PgPool,
    question_id: &str,
    limit: Option<i64>,
    before: Option<(&OffsetDateTime, &str)>,
) -> Result<Vec<WorkWithStats>, ApiError> {
    let question = find_work(pool, question_id)
        .await?
        .ok_or(ApiError::NotFound)?;
    if question.kind != WorkKind::Question {
        return Err(ApiError::NotFound);
    }

    let (at, id) = match before {
        Some((at, id)) => (Some(*at), Some(id)),
        None => (None, None),
    };
    let rows = sqlx::query_as::<_, WorkWithStats>(
        "SELECT w.*, v.duration_seconds, a.question_id, \
                COALESCE(s.views, 0) AS views, \
                COALESCE(s.unique_views, 0) AS unique_views, \
                COALESCE(s.saved_by, 0) AS saved_by, \
                COALESCE(s.likes, 0) AS likes \
         FROM works w \
         LEFT JOIN work_videos v ON v.work_id = w.id \
         LEFT JOIN work_answers a ON a.work_id = w.id \
         LEFT JOIN article_stats s ON s.article_id = w.id \
         WHERE w.kind = 'answer' AND a.question_id = $1 \
           AND w.status = 'published' AND w.deleted_at IS NULL \
           AND ($2::timestamptz IS NULL OR (w.published_at, w.id) < ($2, $3::text)) \
         ORDER BY w.published_at DESC, w.id DESC \
         LIMIT $4",
    )
    .bind(question_id)
    .bind(at)
    .bind(id)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// 推荐：热度 = 去重阅读 + 收藏 × 5，同分按发布时间倒序（§5.6）。
pub async fn recommended_works(
    pool: &PgPool,
    community_id: &str,
    limit: i64,
) -> Result<Vec<WorkWithStats>, sqlx::Error> {
    sqlx::query_as::<_, WorkWithStats>(
        "SELECT w.*, v.duration_seconds, a.question_id, \
                COALESCE(s.views, 0) AS views, \
                COALESCE(s.unique_views, 0) AS unique_views, \
                COALESCE(s.saved_by, 0) AS saved_by, \
                COALESCE(s.likes, 0) AS likes \
         FROM works w \
         LEFT JOIN work_videos v ON v.work_id = w.id \
         LEFT JOIN work_answers a ON a.work_id = w.id \
         LEFT JOIN article_stats s ON s.article_id = w.id \
         WHERE w.status = 'published' AND w.deleted_at IS NULL \
           AND w.community_id = $2 \
         ORDER BY COALESCE(s.unique_views, 0) + COALESCE(s.saved_by, 0) * 5 DESC, \
                  w.published_at DESC, w.id \
         LIMIT $1",
    )
    .bind(limit)
    .bind(community_id)
    .fetch_all(pool)
    .await
}

/// 社区置顶/精选作品：按置顶时间倒序（keyset 分页）；支持关键字搜索。
pub async fn pinned_works(
    pool: &PgPool,
    community_id: &str,
    pin_kind: crate::communities::PinKind,
    kind: Option<WorkKind>,
    query: Option<&str>,
    limit: Option<i64>,
    before: Option<(&OffsetDateTime, &str)>,
) -> Result<Vec<WorkWithStats>, sqlx::Error> {
    let (at, id) = match before {
        Some((at, id)) => (Some(*at), Some(id)),
        None => (None, None),
    };
    sqlx::query_as::<_, WorkWithStats>(
        "SELECT w.*, v.duration_seconds, a.question_id, \
                COALESCE(s.views, 0) AS views, \
                COALESCE(s.unique_views, 0) AS unique_views, \
                COALESCE(s.saved_by, 0) AS saved_by, \
                COALESCE(s.likes, 0) AS likes \
         FROM community_pins p \
         JOIN works w ON w.id = p.work_id \
         LEFT JOIN work_videos v ON v.work_id = w.id \
         LEFT JOIN work_answers a ON a.work_id = w.id \
         LEFT JOIN article_stats s ON s.article_id = w.id \
         WHERE p.community_id = $1 AND p.kind = $2::pin_kind \
           AND w.status = 'published' AND w.deleted_at IS NULL \
           AND ($3::work_kind IS NULL OR w.kind = $3) \
           AND ($4::timestamptz IS NULL OR (p.pinned_at, w.id) < ($4, $5::text)) \
           AND ($6::text IS NULL OR position(lower($6) in lower(w.title || ' ' || w.body)) > 0) \
         ORDER BY p.pinned_at DESC, w.id DESC \
         LIMIT $7",
    )
    .bind(community_id)
    .bind(pin_kind)
    .bind(kind)
    .bind(at)
    .bind(id)
    .bind(query)
    .bind(limit)
    .fetch_all(pool)
    .await
}

/// 社区作品排行行：作品 + 统计 + 评论数 + 热度分。
#[derive(Debug, Clone, FromRow)]
pub struct WorkRankingRow {
    #[sqlx(flatten)]
    pub work: WorkWithStats,
    pub comment_count: i64,
    pub score: i64,
}

/// 社区作品热度排行：`score = unique_views + saved_by*5 + likes*2 + comment_count*3`。
pub async fn ranking_works(
    pool: &PgPool,
    community_id: &str,
    cutoff: Option<OffsetDateTime>,
    limit: i64,
) -> Result<Vec<WorkRankingRow>, sqlx::Error> {
    sqlx::query_as::<_, WorkRankingRow>(
        "SELECT w.*, v.duration_seconds, a.question_id, \
                COALESCE(s.views, 0) AS views, \
                COALESCE(s.unique_views, 0) AS unique_views, \
                COALESCE(s.saved_by, 0) AS saved_by, \
                COALESCE(s.likes, 0) AS likes, \
                (SELECT count(*) FROM comments c WHERE c.work_id = w.id)::bigint AS comment_count, \
                (COALESCE(s.unique_views, 0) + COALESCE(s.saved_by, 0) * 5 \
                 + COALESCE(s.likes, 0) * 2 \
                 + (SELECT count(*) FROM comments c WHERE c.work_id = w.id) * 3)::bigint AS score \
         FROM works w \
         LEFT JOIN work_videos v ON v.work_id = w.id \
         LEFT JOIN work_answers a ON a.work_id = w.id \
         LEFT JOIN article_stats s ON s.article_id = w.id \
         WHERE w.community_id = $1 AND w.status = 'published' AND w.deleted_at IS NULL \
           AND ($2::timestamptz IS NULL OR w.published_at >= $2) \
         ORDER BY score DESC, w.published_at DESC, w.id DESC \
         LIMIT $3",
    )
    .bind(community_id)
    .bind(cutoff)
    .bind(limit)
    .fetch_all(pool)
    .await
}

/// `GET /me/works` 的 status 过滤。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MyWorksStatus {
    Published,
    Draft,
    All,
}

impl MyWorksStatus {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "published" => Some(Self::Published),
            "draft" => Some(Self::Draft),
            "all" => Some(Self::All),
            _ => None,
        }
    }

    fn parts(self) -> (&'static str, &'static str) {
        match self {
            Self::Published => ("w.status = 'published'", "w.published_at"),
            Self::Draft => ("w.status = 'draft'", "w.updated_at"),
            Self::All => ("TRUE", "COALESCE(w.published_at, w.updated_at)"),
        }
    }
}

/// 我的作品：支持 status 过滤与 keyset 分页（契约 v1.3）。
pub async fn my_works(
    pool: &PgPool,
    user_id: &str,
    status: MyWorksStatus,
    limit: Option<i64>,
    before: Option<(&OffsetDateTime, &str)>,
) -> Result<Vec<WorkWithStats>, sqlx::Error> {
    let (filter, sort) = status.parts();
    let (at, id) = match before {
        Some((at, id)) => (Some(*at), Some(id)),
        None => (None, None),
    };
    let sql = format!(
        "SELECT w.*, v.duration_seconds, a.question_id, \
                COALESCE(s.views, 0) AS views, \
                COALESCE(s.unique_views, 0) AS unique_views, \
                COALESCE(s.saved_by, 0) AS saved_by, \
                COALESCE(s.likes, 0) AS likes \
         FROM works w \
         LEFT JOIN work_videos v ON v.work_id = w.id \
         LEFT JOIN work_answers a ON a.work_id = w.id \
         LEFT JOIN article_stats s ON s.article_id = w.id \
         WHERE w.author_id = $1 AND w.deleted_at IS NULL AND {filter} \
           AND ($2::timestamptz IS NULL OR ({sort}, w.id) < ($2, $3::text)) \
         ORDER BY {sort} DESC, w.id DESC \
         LIMIT $4"
    );
    sqlx::query_as::<_, WorkWithStats>(&sql)
        .bind(user_id)
        .bind(at)
        .bind(id)
        .bind(limit)
        .fetch_all(pool)
        .await
}

/// 解析「我的作品」的游标：作品 id → 对应排序时间。
/// 解析「我的作品」的游标：作品 id → 对应排序时间；不存在返回 `None`。
pub async fn cursor_time_mine(
    pool: &PgPool,
    work_id: &str,
    user_id: &str,
    status: MyWorksStatus,
) -> Result<Option<OffsetDateTime>, sqlx::Error> {
    let (filter, sort) = status.parts();
    let sql = format!(
        "SELECT {sort} FROM works w WHERE w.id = $1 AND w.author_id = $2 AND w.deleted_at IS NULL AND {filter}"
    );
    sqlx::query_scalar::<_, OffsetDateTime>(&sql)
        .bind(work_id)
        .bind(user_id)
        .fetch_optional(pool)
        .await
}

/// UV 的「天」：按配置的日界时区归日（契约 v1.3，默认 UTC）。
pub fn uv_day(now: OffsetDateTime, offset_minutes: i32) -> time::Date {
    let offset =
        time::UtcOffset::from_whole_seconds(offset_minutes * 60).unwrap_or(time::UtcOffset::UTC);
    now.to_offset(offset).date()
}

/// 记录一次阅读：总阅读每次 +1；登录用户的 UV 同账号同天只计一次。
pub async fn record_view(
    pool: &PgPool,
    work_id: &str,
    viewer: Option<&str>,
    uv_day_offset_minutes: i32,
) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("UPDATE article_stats SET views = views + 1 WHERE article_id = $1")
        .bind(work_id)
        .execute(&mut *tx)
        .await?;

    let mut counted = false;
    if let Some(user_id) = viewer {
        let inserted = sqlx::query(
            "INSERT INTO work_view_days (work_id, user_id, view_day) VALUES ($1, $2, $3) \
             ON CONFLICT (work_id, user_id, view_day) DO NOTHING",
        )
        .bind(work_id)
        .bind(user_id)
        .bind(uv_day(OffsetDateTime::now_utc(), uv_day_offset_minutes))
        .execute(&mut *tx)
        .await?
        .rows_affected();

        if inserted == 1 {
            sqlx::query(
                "UPDATE article_stats SET unique_views = unique_views + 1 WHERE article_id = $1",
            )
            .bind(work_id)
            .execute(&mut *tx)
            .await?;
            counted = true;
        }
    }

    tx.commit().await?;
    Ok(counted)
}

/// 幂等切换收藏，返回最新状态；计数与明细在同一事务内维护。
pub async fn toggle_save(pool: &PgPool, work_id: &str, user_id: &str) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;
    // 行锁串行化并发切换，避免计数与明细不一致
    sqlx::query("SELECT 1 FROM article_stats WHERE article_id = $1 FOR UPDATE")
        .bind(work_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(sqlx::Error::RowNotFound)?;

    let removed = sqlx::query("DELETE FROM work_saves WHERE work_id = $1 AND user_id = $2")
        .bind(work_id)
        .bind(user_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();

    let saved = if removed == 0 {
        sqlx::query("INSERT INTO work_saves (work_id, user_id) VALUES ($1, $2)")
            .bind(work_id)
            .bind(user_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE article_stats SET saved_by = saved_by + 1 WHERE article_id = $1")
            .bind(work_id)
            .execute(&mut *tx)
            .await?;
        true
    } else {
        sqlx::query("UPDATE article_stats SET saved_by = saved_by - 1 WHERE article_id = $1")
            .bind(work_id)
            .execute(&mut *tx)
            .await?;
        false
    };

    tx.commit().await?;
    Ok(saved)
}

/// 幂等切换点赞，返回最新状态。
#[derive(Debug, Clone, FromRow)]
struct LikeWorkRow {
    author_id: String,
    community_id: String,
    status: WorkStatus,
}

pub async fn toggle_like(pool: &PgPool, work_id: &str, user_id: &str) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let work = sqlx::query_as::<_, LikeWorkRow>(
        "SELECT author_id, community_id, status FROM works WHERE id = $1",
    )
    .bind(work_id)
    .fetch_optional(&mut *tx)
    .await?;
    sqlx::query("SELECT 1 FROM article_stats WHERE article_id = $1 FOR UPDATE")
        .bind(work_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(sqlx::Error::RowNotFound)?;

    let removed = sqlx::query("DELETE FROM work_likes WHERE work_id = $1 AND user_id = $2")
        .bind(work_id)
        .bind(user_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();

    let liked = if removed == 0 {
        sqlx::query("INSERT INTO work_likes (work_id, user_id) VALUES ($1, $2)")
            .bind(work_id)
            .bind(user_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE article_stats SET likes = likes + 1 WHERE article_id = $1")
            .bind(work_id)
            .execute(&mut *tx)
            .await?;
        if let Some(work) = work
            && work.status == WorkStatus::Published
        {
            crate::communities::award_like_received(
                &mut tx,
                &work.community_id,
                &work.author_id,
                work_id,
                user_id,
            )
            .await?;
        }
        true
    } else {
        sqlx::query("UPDATE article_stats SET likes = likes - 1 WHERE article_id = $1")
            .bind(work_id)
            .execute(&mut *tx)
            .await?;
        false
    };

    tx.commit().await?;
    Ok(liked)
}

/// 导入文章正文上限（契约 v4.3：`POST /works/import`）。
pub const IMPORT_MAX_CHARS: usize = 20_000;

/// 从 Markdown / 纯文本生成草稿：首个非空行作为标题，其余作为正文。
pub async fn import_markdown(
    pool: &PgPool,
    author_id: &str,
    content: &str,
    cover_color: &str,
    cover_url: Option<&str>,
    community_id: &str,
) -> Result<WorkRow, ApiError> {
    let content = content.strip_prefix('\u{feff}').unwrap_or(content);

    let mut title: Option<String> = None;
    let mut body_lines: Vec<&str> = Vec::new();
    for line in content.lines() {
        if title.is_none() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let heading = trimmed.trim_start_matches('#').trim();
            if heading.is_empty() {
                continue;
            }
            title = Some(heading.to_owned());
        } else {
            body_lines.push(line);
        }
    }

    let title = title.ok_or(ApiError::InvalidFile("文件内容为空"))?;
    let body = body_lines.join("\n");
    let body = body.trim();
    if body.chars().count() > IMPORT_MAX_CHARS {
        return Err(ApiError::InvalidFile("正文超过 20000 字"));
    }

    create_draft(
        pool,
        author_id,
        DraftInput {
            title,
            body: body.to_owned(),
            kind: WorkKind::Article,
            cover_color: cover_color.to_owned(),
            cover_url: cover_url.map(str::to_owned),
            duration_seconds: None,
            question_id: None,
            community_id: community_id.to_owned(),
        },
    )
    .await
}

/// 创建草稿的输入（契约 v1.2 `POST /works`）。
#[derive(Debug, Clone)]
pub struct DraftInput {
    pub title: String,
    pub body: String,
    pub kind: WorkKind,
    pub cover_color: String,
    pub cover_url: Option<String>,
    pub duration_seconds: Option<i32>,
    pub question_id: Option<String>,
    pub community_id: String,
}

/// 编辑草稿的补丁（`None` 表示保持原值）。
#[derive(Debug, Clone, Default)]
pub struct DraftPatch {
    pub title: Option<String>,
    pub body: Option<String>,
    pub cover_color: Option<String>,
    pub cover_url: Option<String>,
    pub duration_seconds: Option<i32>,
}

/// 创建草稿：状态 `draft`，同时初始化统计行。
pub async fn create_draft(
    pool: &PgPool,
    author_id: &str,
    input: DraftInput,
) -> Result<WorkRow, ApiError> {
    let title = validate_title(&input.title)?;
    let body = validate_body(&input.body)?;
    let cover_color = validate_cover_color(&input.cover_color)?;
    let cover_url = validate_cover_url(input.cover_url.as_deref())?;
    let duration = validate_duration(input.kind, input.duration_seconds)?;
    crate::communities::ensure_can_post(pool, &input.community_id, author_id).await?;
    let question_id = validate_question_ref(
        pool,
        input.kind,
        input.question_id.as_deref(),
        &input.community_id,
    )
    .await?;

    let id = format!("w_{}", uuid::Uuid::new_v4().simple());
    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO works (id, author_id, community_id, title, body, kind, status, \
                            cover_color, cover_url, updated_at) \
         VALUES ($1, $2, $3, $4, $5, $6, 'draft', $7, $8, now())",
    )
    .bind(&id)
    .bind(author_id)
    .bind(&input.community_id)
    .bind(&title)
    .bind(&body)
    .bind(input.kind)
    .bind(&cover_color)
    .bind(&cover_url)
    .execute(&mut *tx)
    .await?;
    // 类型专属字段写入扩展表（复合外键保证与 works.kind 一致）
    match input.kind {
        WorkKind::Video => {
            let seconds = duration.ok_or(ApiError::Invalid("视频作品需要提供 durationSeconds"))?;
            sqlx::query("INSERT INTO work_videos (work_id, duration_seconds) VALUES ($1, $2)")
                .bind(&id)
                .bind(seconds)
                .execute(&mut *tx)
                .await?;
        }
        WorkKind::Answer => {
            let question_id = question_id.ok_or(ApiError::Invalid("回答必须提供 questionId"))?;
            sqlx::query("INSERT INTO work_answers (work_id, question_id) VALUES ($1, $2)")
                .bind(&id)
                .bind(&question_id)
                .execute(&mut *tx)
                .await?;
        }
        WorkKind::Article | WorkKind::Question => {}
    }
    sqlx::query("INSERT INTO article_stats (article_id) VALUES ($1)")
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    find_work(pool, &id).await?.ok_or(ApiError::NotFound)
}

/// 编辑自己的草稿；已发布返回 `409 work_locked`，他人的草稿按不存在处理。
pub async fn update_draft(
    pool: &PgPool,
    work_id: &str,
    user_id: &str,
    patch: DraftPatch,
) -> Result<WorkRow, ApiError> {
    let work = find_work(pool, work_id).await?.ok_or(ApiError::NotFound)?;
    if work.author_id != user_id {
        return Err(ApiError::NotFound);
    }
    if work.status != WorkStatus::Draft {
        return Err(ApiError::WorkLocked);
    }

    let title = validate_title(patch.title.as_deref().unwrap_or(&work.title))?;
    let body = validate_body(patch.body.as_deref().unwrap_or(&work.body))?;
    let cover_color =
        validate_cover_color(patch.cover_color.as_deref().unwrap_or(&work.cover_color))?;
    let cover_url = validate_cover_url(patch.cover_url.as_deref().or(work.cover_url.as_deref()))?;
    let duration = validate_duration(work.kind, patch.duration_seconds.or(work.duration_seconds))?;

    let mut tx = pool.begin().await?;
    sqlx::query(
        "UPDATE works SET title = $2, body = $3, cover_color = $4, cover_url = $5, \
                          updated_at = now() \
         WHERE id = $1",
    )
    .bind(work_id)
    .bind(&title)
    .bind(&body)
    .bind(&cover_color)
    .bind(&cover_url)
    .execute(&mut *tx)
    .await?;

    // 视频时长存放在扩展表，仅视频类型需要同步
    if work.kind == WorkKind::Video
        && let Some(seconds) = duration
    {
        sqlx::query("UPDATE work_videos SET duration_seconds = $2 WHERE work_id = $1")
            .bind(work_id)
            .bind(seconds)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;

    find_work(pool, work_id).await?.ok_or(ApiError::NotFound)
}

/// 下架自己的作品：published → draft，`publishedAt` 置空（契约 v3.0）。
pub async fn unpublish(pool: &PgPool, work_id: &str, user_id: &str) -> Result<WorkRow, ApiError> {
    let work = find_work(pool, work_id).await?.ok_or(ApiError::NotFound)?;
    if work.author_id != user_id {
        return Err(ApiError::NotFound);
    }
    if work.status != WorkStatus::Published {
        return Err(ApiError::NotPublished);
    }

    sqlx::query(
        "UPDATE works SET status = 'draft', published_at = NULL, updated_at = now() \
         WHERE id = $1",
    )
    .bind(work_id)
    .execute(pool)
    .await?;

    find_work(pool, work_id).await?.ok_or(ApiError::NotFound)
}

/// 作品是否存在（未删除）。
pub async fn ensure_exists(pool: &PgPool, work_id: &str) -> Result<(), ApiError> {
    find_work(pool, work_id)
        .await?
        .map(|_| ())
        .ok_or(ApiError::NotFound)
}

/// 在给定连接/事务内软删除作品（举报审核使用）。
pub async fn soft_delete_in_tx(
    conn: &mut sqlx::PgConnection,
    work_id: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE works SET deleted_at = now(), updated_at = now() \
         WHERE deleted_at IS NULL AND (id = $1 OR id IN (SELECT work_id FROM work_answers WHERE question_id = $1))",
    )
    .bind(work_id)
    .execute(conn)
    .await?;
    Ok(())
}

/// 软删除自己的作品：之后任何读取都 404（契约 v3.0）。
pub async fn delete(pool: &PgPool, work_id: &str, user_id: &str) -> Result<(), ApiError> {
    let work = find_work(pool, work_id).await?.ok_or(ApiError::NotFound)?;
    if work.author_id != user_id {
        return Err(ApiError::NotFound);
    }

    // 删除问题时，其下回答一并软删除
    sqlx::query(
        "UPDATE works SET deleted_at = now(), updated_at = now() \
         WHERE deleted_at IS NULL AND (id = $1 OR id IN (SELECT work_id FROM work_answers WHERE question_id = $1))",
    )
    .bind(work_id)
    .execute(pool)
    .await?;
    Ok(())
}

/// 发布自己的草稿；重复发布返回 `409 already_published`。
pub async fn publish(pool: &PgPool, work_id: &str, user_id: &str) -> Result<WorkRow, ApiError> {
    let work = find_work(pool, work_id).await?.ok_or(ApiError::NotFound)?;
    if work.author_id != user_id {
        return Err(ApiError::NotFound);
    }
    if work.status == WorkStatus::Published {
        return Err(ApiError::AlreadyPublished);
    }
    crate::communities::ensure_active(pool, &work.community_id).await?;

    let mut tx = pool.begin().await?;
    sqlx::query(
        "UPDATE works SET status = 'published', published_at = now(), updated_at = now() \
         WHERE id = $1",
    )
    .bind(work_id)
    .execute(&mut *tx)
    .await?;
    crate::communities::award_work_published(&mut tx, &work.community_id, &work.author_id, work_id)
        .await?;
    tx.commit().await?;

    find_work(pool, work_id).await?.ok_or(ApiError::NotFound)
}

fn validate_title(value: &str) -> Result<String, ApiError> {
    let value = value.trim();
    if !(1..=TITLE_MAX_CHARS).contains(&value.chars().count()) {
        return Err(ApiError::Invalid("标题需 1–100 个字符"));
    }
    if value.chars().any(char::is_control) {
        return Err(ApiError::Invalid("标题包含非法字符"));
    }
    Ok(value.to_owned())
}

fn validate_body(value: &str) -> Result<String, ApiError> {
    let value = value.trim_end();
    if value.chars().count() > BODY_MAX_CHARS {
        return Err(ApiError::Invalid("正文最多 20000 字"));
    }
    if value
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(ApiError::Invalid("正文包含非法字符"));
    }
    Ok(value.to_owned())
}

fn validate_cover_color(value: &str) -> Result<String, ApiError> {
    let value = value.trim();
    if value.is_empty()
        || value.chars().count() > COVER_COLOR_MAX_CHARS
        || value.chars().any(char::is_control)
    {
        return Err(ApiError::Invalid("封面颜色不合法"));
    }
    Ok(value.to_owned())
}

fn validate_cover_url(value: Option<&str>) -> Result<Option<String>, ApiError> {
    let Some(url) = value else {
        return Ok(None);
    };
    let url = url.trim();
    if url.is_empty() {
        return Ok(None);
    }
    let valid = url.chars().count() <= COVER_URL_MAX_CHARS
        && !url.chars().any(char::is_control)
        && (url.starts_with("http://")
            || url.starts_with("https://")
            || url.starts_with("/media/"));
    if !valid {
        return Err(ApiError::Invalid("封面地址必须是 http(s) 链接"));
    }
    Ok(Some(url.to_owned()))
}

fn validate_duration(kind: WorkKind, duration: Option<i32>) -> Result<Option<i32>, ApiError> {
    match kind {
        WorkKind::Video => match duration {
            Some(seconds) if seconds > 0 => Ok(Some(seconds)),
            _ => Err(ApiError::Invalid("视频作品需要提供 durationSeconds")),
        },
        WorkKind::Article | WorkKind::Question | WorkKind::Answer => match duration {
            None => Ok(None),
            Some(_) => Err(ApiError::Invalid("只有视频作品接受 durationSeconds")),
        },
    }
}

/// 校验回答的 question_id：回答必须指向存在且未删除的问题作品；其他类型不接受 questionId。
async fn validate_question_ref(
    pool: &PgPool,
    kind: WorkKind,
    question_id: Option<&str>,
    community_id: &str,
) -> Result<Option<String>, ApiError> {
    match kind {
        WorkKind::Answer => {
            let question_id = question_id.ok_or(ApiError::Invalid("回答必须提供 questionId"))?;
            if !crate::api::is_valid_id(question_id) {
                return Err(ApiError::Invalid("questionId 不合法"));
            }
            let target = find_work(pool, question_id)
                .await?
                .ok_or(ApiError::Invalid("questionId 指向的问题不存在"))?;
            if target.kind != WorkKind::Question {
                return Err(ApiError::Invalid("questionId 必须指向问题作品"));
            }
            if target.community_id != community_id {
                return Err(ApiError::Invalid("回答必须与问题属于同一社区"));
            }
            Ok(Some(question_id.to_owned()))
        }
        _ => {
            if question_id.is_some() {
                return Err(ApiError::Invalid("只有回答才接受 questionId"));
            }
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::datetime;

    #[test]
    fn excerpt_collapses_newlines_and_truncates() {
        assert_eq!(excerpt("第一段\n第二段"), "第一段 第二段");
        assert_eq!(excerpt("  前后空白  "), "前后空白");
        assert!(excerpt("").is_empty());

        let long = "好".repeat(80);
        assert_eq!(excerpt(&long).chars().count(), EXCERPT_CHARS);
    }

    #[test]
    fn uv_day_uses_configured_offset() {
        // 北京时间 2026-12-13 00:30，在 UTC 属 12-12、在 +08:00 属 12-13
        let beijing_late = datetime!(2026-12-13 00:30:00 +08:00);
        assert_eq!(uv_day(beijing_late, 0).to_string(), "2026-12-12");
        assert_eq!(uv_day(beijing_late, 480).to_string(), "2026-12-13");

        // UTC 23:59 与 00:01 分属两天
        assert_eq!(
            uv_day(datetime!(2026-12-12 23:59:00 UTC), 0).to_string(),
            "2026-12-12"
        );
        assert_eq!(
            uv_day(datetime!(2026-12-13 00:01:00 UTC), 0).to_string(),
            "2026-12-13"
        );
    }
}

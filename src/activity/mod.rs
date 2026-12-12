//! 动态流：已连接 / 互动过的人的作品发布与徽章派发（契约 `business-rules.md §7`）。
//!
//! 事件直接从 `works` / `grants` 派生（v1 没有发布接口，作品事件不能用"发布时写入"），
//! `activity_events` 保留给将来的推送/通知。

use std::collections::HashMap;

use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;

use crate::api::dto::{ActivityArticle, ActivityBadge, ActivityEvent, ActivityKind};
use crate::users::{self, UserRow};
use crate::works::WorkKind;

pub mod handler;

/// 动态条数上限（契约：最近 30 条，不分页）。
pub const ACTIVITY_LIMIT: i64 = 30;
/// 作品摘要长度（契约：60 字）。
pub const EXCERPT_CHARS: usize = 60;

#[derive(Debug, Clone, FromRow)]
struct FeedRow {
    kind: ActivityKind,
    ref_id: String,
    at: OffsetDateTime,
    user_id: String,
}

#[derive(Debug, Clone, FromRow)]
struct ArticlePayloadRow {
    id: String,
    title: String,
    body: String,
    cover_url: Option<String>,
    cover_color: String,
    kind: WorkKind,
    unique_views: i64,
    saved_by: i32,
    likes: i32,
}

#[derive(Debug, Clone, FromRow)]
struct BadgePayloadRow {
    grant_id: String,
    name: String,
    influence: i32,
    description: String,
    article_title: Option<String>,
}

/// 截取摘要：换行折叠为空格，按 Unicode 标量取前 60 字（G-13 同口径）。
pub fn excerpt(body: &str) -> String {
    let normalized: String = body
        .chars()
        .map(|c| if c == '\n' || c == '\r' { ' ' } else { c })
        .collect();
    normalized.trim().chars().take(EXCERPT_CHARS).collect()
}

/// 动态流：只含「已连接 ∪ 我反馈过 ∪ 反馈过我」的人（不含自己），时间倒序（keyset 分页）。
pub async fn feed(
    pool: &PgPool,
    viewer_id: &str,
    limit: Option<i64>,
    before: Option<(&OffsetDateTime, &str)>,
) -> Result<Vec<ActivityEvent>, sqlx::Error> {
    let (at, id) = match before {
        Some((at, id)) => (Some(*at), Some(id)),
        None => (None, None),
    };
    let rows = sqlx::query_as::<_, FeedRow>(
        "WITH people AS ( \
             SELECT user_b AS id FROM connections WHERE user_a = $1 \
             UNION SELECT user_a FROM connections WHERE user_b = $1 \
             UNION SELECT target_id FROM reactions WHERE user_id = $1 \
             UNION SELECT user_id FROM reactions WHERE target_id = $1 \
         ), events AS ( \
             SELECT 'article'::activity_kind AS kind, w.id AS ref_id, w.published_at AS at, \
                    w.author_id AS user_id \
             FROM works w \
             WHERE w.status = 'published' AND w.published_at IS NOT NULL \
               AND w.author_id IN (SELECT id FROM people) \
             UNION ALL \
             SELECT 'badge'::activity_kind AS kind, g.id AS ref_id, g.awarded_at AS at, \
                    g.user_id \
             FROM grants g \
             WHERE g.user_id IN (SELECT id FROM people) \
         ) \
         SELECT kind, ref_id, at, user_id FROM events \
         WHERE ($2::timestamptz IS NULL OR (at, ref_id) < ($2, $3::text)) \
         ORDER BY at DESC, ref_id DESC \
         LIMIT $4",
    )
    .bind(viewer_id)
    .bind(at)
    .bind(id)
    .bind(limit)
    .fetch_all(pool)
    .await?;

    let article_ids: Vec<String> = rows
        .iter()
        .filter(|row| row.kind == ActivityKind::Article)
        .map(|row| row.ref_id.clone())
        .collect();
    let badge_ids: Vec<String> = rows
        .iter()
        .filter(|row| row.kind == ActivityKind::Badge)
        .map(|row| row.ref_id.clone())
        .collect();

    let articles = article_payloads(pool, &article_ids).await?;
    let badges = badge_payloads(pool, &badge_ids).await?;

    let mut user_ids: Vec<String> = rows.iter().map(|row| row.user_id.clone()).collect();
    user_ids.sort();
    user_ids.dedup();
    let authors: HashMap<String, UserRow> = users::find_many(pool, &user_ids).await?;

    let mut events = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(user) = authors.get(&row.user_id).cloned() else {
            continue;
        };
        let (article, badge) = match row.kind {
            ActivityKind::Article => (
                articles.get(&row.ref_id).map(|payload| ActivityArticle {
                    id: payload.id.clone(),
                    title: payload.title.clone(),
                    excerpt: excerpt(&payload.body),
                    cover_url: payload.cover_url.clone(),
                    cover_color: payload.cover_color.clone(),
                    kind: payload.kind,
                    unique_views: payload.unique_views,
                    saved_by: payload.saved_by,
                    likes: payload.likes,
                }),
                None,
            ),
            ActivityKind::Badge => (
                None,
                badges.get(&row.ref_id).map(|payload| ActivityBadge {
                    grant_id: payload.grant_id.clone(),
                    name: payload.name.clone(),
                    influence: payload.influence,
                    description: payload.description.clone(),
                    article_title: payload.article_title.clone(),
                }),
            ),
        };
        // 作者信息只在同一用户出现一次时移除，跨事件复用需要克隆
        events.push(ActivityEvent {
            id: format!("{}:{}", kind_prefix(row.kind), row.ref_id),
            kind: row.kind,
            at: row.at,
            user: user.into_dto(),
            article,
            badge,
        });
    }

    Ok(events)
}

/// 解析动态游标：事件 id（`article:a1` / `badge:grant-6`）→ 该事件时间。
pub async fn cursor_time(
    event_id: &str,
    pool: &PgPool,
) -> Result<Option<OffsetDateTime>, sqlx::Error> {
    let Some((kind, ref_id)) = event_id.split_once(':') else {
        return Ok(None);
    };
    let at = match kind {
        "article" => {
            sqlx::query_scalar::<_, OffsetDateTime>(
                "SELECT published_at FROM works WHERE id = $1 AND status = 'published'",
            )
            .bind(ref_id)
            .fetch_optional(pool)
            .await?
        }
        "badge" => {
            sqlx::query_scalar::<_, OffsetDateTime>("SELECT awarded_at FROM grants WHERE id = $1")
                .bind(ref_id)
                .fetch_optional(pool)
                .await?
        }
        _ => None,
    };
    Ok(at)
}

fn kind_prefix(kind: ActivityKind) -> &'static str {
    match kind {
        ActivityKind::Article => "article",
        ActivityKind::Badge => "badge",
    }
}

async fn article_payloads(
    pool: &PgPool,
    ids: &[String],
) -> Result<HashMap<String, ArticlePayloadRow>, sqlx::Error> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = sqlx::query_as::<_, ArticlePayloadRow>(
        "SELECT w.id, w.title, w.body, w.cover_url, w.cover_color, w.kind, \
                COALESCE(s.unique_views, 0) AS unique_views, \
                COALESCE(s.saved_by, 0) AS saved_by, \
                COALESCE(s.likes, 0) AS likes \
         FROM works w LEFT JOIN article_stats s ON s.article_id = w.id \
         WHERE w.id = ANY($1)",
    )
    .bind(ids)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(|row| (row.id.clone(), row)).collect())
}

async fn badge_payloads(
    pool: &PgPool,
    ids: &[String],
) -> Result<HashMap<String, BadgePayloadRow>, sqlx::Error> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = sqlx::query_as::<_, BadgePayloadRow>(
        "SELECT g.id AS grant_id, r.name, r.influence, r.description, \
                w.title AS article_title \
         FROM grants g \
         JOIN badge_rules r ON r.id = g.rule_id \
         LEFT JOIN works w ON w.id = g.work_id \
         WHERE g.id = ANY($1)",
    )
    .bind(ids)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| (row.grant_id.clone(), row))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excerpt_collapses_newlines_and_truncates() {
        assert_eq!(excerpt("第一段\n第二段"), "第一段 第二段");
        assert_eq!(excerpt("  前后空白  "), "前后空白");
        assert!(excerpt("").is_empty());

        let long = "好".repeat(80);
        assert_eq!(excerpt(&long).chars().count(), EXCERPT_CHARS);
    }
}

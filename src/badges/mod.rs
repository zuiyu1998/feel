//! 徽章读取与详情（M4/M5）；T+1 派发在 `jobs::badge_dispatch`。

use serde::Serialize;
use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;

use crate::api::dto::{Badge, BadgeArticleRef, BadgeDetail, BadgeRule, BadgeSnapshot};

/// 第一印象 / 徽章墙的上限（契约：前 20 枚）。
pub const MAX_BADGES: i64 = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "badge_dimension", rename_all = "lowercase")]
pub enum BadgeDimension {
    Views,
    Saves,
}

pub mod handler;

#[derive(Debug, Clone, FromRow)]
pub struct BadgeRow {
    pub grant_id: String,
    pub rule_id: String,
    pub name: String,
    pub influence: i32,
    pub awarded_at: OffsetDateTime,
    pub article_id: String,
}

impl From<BadgeRow> for Badge {
    fn from(row: BadgeRow) -> Self {
        Self {
            grant_id: row.grant_id,
            rule_id: row.rule_id,
            name: row.name,
            influence: row.influence,
            awarded_at: row.awarded_at,
            article_id: row.article_id,
        }
    }
}

/// 影响力降序（同影响力按派发时间倒序）。
pub async fn for_user(
    pool: &PgPool,
    user_id: &str,
    limit: i64,
) -> Result<Vec<BadgeRow>, sqlx::Error> {
    sqlx::query_as::<_, BadgeRow>(
        "SELECT g.id AS grant_id, g.rule_id, r.name, r.influence, g.awarded_at, \
                g.work_id AS article_id \
         FROM grants g JOIN badge_rules r ON r.id = g.rule_id \
         WHERE g.user_id = $1 \
         ORDER BY r.influence DESC, g.awarded_at DESC, g.id \
         LIMIT $2",
    )
    .bind(user_id)
    .bind(limit)
    .fetch_all(pool)
    .await
}

/// 徽章总数（`PersonDetail.totalBadges`，不受前 20 限制）。
pub async fn count_for_user(pool: &PgPool, user_id: &str) -> Result<i64, sqlx::Error> {
    let sql = "SELECT count(*)::bigint FROM grants WHERE user_id = $1";
    sqlx::query_scalar::<_, i64>(sql)
        .bind(user_id)
        .fetch_one(pool)
        .await
}

#[derive(Debug, Clone, FromRow)]
struct DetailRow {
    grant_id: String,
    rule_id: String,
    name: String,
    influence: i32,
    awarded_at: OffsetDateTime,
    work_id: String,
    description: String,
    dimension: BadgeDimension,
    threshold: i32,
    article_title: Option<String>,
    snapshot_views: i64,
    snapshot_unique_views: i64,
    snapshot_saved_by: i32,
}

/// 徽章详情：规则 + 证据作品 + 派发快照。
pub async fn detail(pool: &PgPool, grant_id: &str) -> Result<Option<BadgeDetail>, sqlx::Error> {
    let row = sqlx::query_as::<_, DetailRow>(
        "SELECT g.id AS grant_id, g.rule_id, r.name, r.influence, g.awarded_at, \
                g.work_id, r.description, r.dimension, r.threshold, \
                w.title AS article_title, \
                g.snapshot_views, g.snapshot_unique_views, g.snapshot_saved_by \
         FROM grants g \
         JOIN badge_rules r ON r.id = g.rule_id \
         LEFT JOIN works w ON w.id = g.work_id \
         WHERE g.id = $1",
    )
    .bind(grant_id)
    .fetch_optional(pool)
    .await?;

    let Some(row) = row else {
        return Ok(None);
    };

    let article = row.article_title.map(|title| BadgeArticleRef {
        id: row.work_id.clone(),
        title,
    });

    Ok(Some(BadgeDetail {
        badge: Badge {
            grant_id: row.grant_id,
            rule_id: row.rule_id.clone(),
            name: row.name.clone(),
            influence: row.influence,
            awarded_at: row.awarded_at,
            article_id: row.work_id,
        },
        rule: BadgeRule {
            id: row.rule_id,
            name: row.name,
            description: row.description,
            dimension: row.dimension,
            threshold: row.threshold,
            influence: row.influence,
        },
        article,
        snapshot: BadgeSnapshot {
            views: row.snapshot_views,
            unique_views: row.snapshot_unique_views,
            saved_by: row.snapshot_saved_by,
        },
        awarded_at: row.awarded_at,
    }))
}

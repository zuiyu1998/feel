//! 徽章读取（M4）；T+1 派发在 M5 实现。

use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;

use crate::api::dto::Badge;

/// 第一印象 / 徽章墙的上限（契约：前 20 枚）。
pub const MAX_BADGES: i64 = 20;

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

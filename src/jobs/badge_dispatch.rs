//! T+1 徽章派发：扫描已发布作品的统计，命中规则即派发，幂等可重跑。
//!
//! 规则见契约 `business-rules.md §5` 与设计文档 §5.7。

use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DispatchReport {
    /// 本次实际新派发的徽章数。
    pub granted: i64,
}

#[derive(Debug, Clone, FromRow)]
struct GrantedRow {
    id: String,
    user_id: String,
    awarded_at: OffsetDateTime,
}

/// 执行一次派发。
///
/// - 只扫描 `status = 'published'` 的作品；
/// - 同一「规则 + 用户」只派发一次，取最早达标的作品作为证据；
/// - `grants_dedupe_uq` + `ON CONFLICT DO NOTHING` 保证可重复执行；
/// - 新派发同时写一条 `activity_events(kind = 'badge')`。
pub async fn dispatch(pool: &PgPool) -> Result<DispatchReport, sqlx::Error> {
    let mut tx = pool.begin().await?;

    let granted = sqlx::query_as::<_, GrantedRow>(
        "WITH hits AS ( \
             SELECT DISTINCT ON (r.id, w.author_id) \
                    r.id AS rule_id, w.author_id AS user_id, w.id AS work_id, \
                    s.views, s.unique_views, s.saved_by \
             FROM badge_rules r \
             JOIN works w ON w.status = 'published' \
             JOIN article_stats s ON s.article_id = w.id \
             WHERE (r.dimension = 'views' AND s.unique_views >= r.threshold) \
                OR (r.dimension = 'saves' AND s.saved_by >= r.threshold) \
             ORDER BY r.id, w.author_id, w.published_at ASC, w.id \
         ) \
         INSERT INTO grants (id, rule_id, user_id, work_id, snapshot_views, \
                             snapshot_unique_views, snapshot_saved_by, awarded_at) \
         SELECT 'grant-' || gen_random_uuid(), rule_id, user_id, work_id, \
                views, unique_views, saved_by, now() \
         FROM hits \
         ON CONFLICT (rule_id, user_id) DO NOTHING \
         RETURNING id, user_id, awarded_at",
    )
    .fetch_all(&mut *tx)
    .await?;

    for row in &granted {
        sqlx::query(
            "INSERT INTO activity_events (id, kind, user_id, grant_id, at) \
             VALUES ($1, 'badge', $2, $3, $4)",
        )
        .bind(format!("evt-{}", Uuid::new_v4().simple()))
        .bind(&row.user_id)
        .bind(&row.id)
        .bind(row.awarded_at)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;
    Ok(DispatchReport {
        granted: granted.len() as i64,
    })
}

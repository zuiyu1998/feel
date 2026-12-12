//! 计数核对任务：把 `article_stats` 的派生计数与明细表对比，发现漂移只告警不自动改。
//!
//! `views` / `unique_views` 是事件计数（没有明细可回溯），因此只核对
//! `saved_by = count(work_saves)` 与 `likes = count(work_likes)`。

use sqlx::{FromRow, PgPool};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReconcileReport {
    pub checked: i64,
    pub drifted: i64,
}

#[derive(Debug, Clone, FromRow)]
struct StatRow {
    article_id: String,
    saved_by: i32,
    likes: i32,
    actual_saves: i32,
    actual_likes: i32,
}

pub async fn run(pool: &PgPool) -> Result<ReconcileReport, sqlx::Error> {
    let rows = sqlx::query_as::<_, StatRow>(
        "SELECT s.article_id, s.saved_by, s.likes, \
                (SELECT count(*)::integer FROM work_saves w WHERE w.work_id = s.article_id) \
                    AS actual_saves, \
                (SELECT count(*)::integer FROM work_likes w WHERE w.work_id = s.article_id) \
                    AS actual_likes \
         FROM article_stats s \
         ORDER BY s.article_id",
    )
    .fetch_all(pool)
    .await?;

    let mut report = ReconcileReport {
        checked: rows.len() as i64,
        drifted: 0,
    };
    for row in rows {
        if row.saved_by != row.actual_saves || row.likes != row.actual_likes {
            report.drifted += 1;
            tracing::warn!(
                article_id = %row.article_id,
                saved_by = row.saved_by,
                actual_saves = row.actual_saves,
                likes = row.likes,
                actual_likes = row.actual_likes,
                "article_stats 计数漂移"
            );
        }
    }
    Ok(report)
}

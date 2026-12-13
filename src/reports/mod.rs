//! 举报：创建（评论）、运营列表、处理（契约 v3.0）。

use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;

use crate::api::dto::{Report, ReportStatus};
use crate::error::ApiError;

pub const MAX_REASON_CHARS: usize = 200;
pub const MAX_NOTE_CHARS: usize = 200;

pub mod handler;

#[derive(Debug, Clone, FromRow)]
pub struct ReportRow {
    pub id: String,
    pub target_type: String,
    pub target_id: String,
    pub reason: String,
    pub status: ReportStatus,
    pub created_at: OffsetDateTime,
    pub reviewed_at: Option<OffsetDateTime>,
    pub note: Option<String>,
}

impl From<ReportRow> for Report {
    fn from(row: ReportRow) -> Self {
        Self {
            id: row.id,
            target_type: row.target_type,
            target_id: row.target_id,
            reason: row.reason,
            status: row.status,
            created_at: row.created_at,
            reviewed_at: row.reviewed_at,
            note: row.note,
        }
    }
}

/// 举报评论：同一用户对同一评论只允许一条 pending（409 already_reported）。
pub async fn create_comment_report(
    pool: &PgPool,
    reporter_id: &str,
    comment_id: &str,
    reason: &str,
) -> Result<Report, ApiError> {
    let reason = validate_reason(reason)?;
    crate::comments::ensure_exists(pool, comment_id).await?;

    let id = format!("r_{}", uuid::Uuid::new_v4().simple());
    let result = sqlx::query(
        "INSERT INTO reports (id, reporter_id, target_type, target_id, reason) \
         VALUES ($1, $2, 'comment', $3, $4)",
    )
    .bind(&id)
    .bind(reporter_id)
    .bind(comment_id)
    .bind(&reason)
    .execute(pool)
    .await;

    match result {
        Ok(_) => {}
        Err(error) if is_unique_violation(&error) => return Err(ApiError::AlreadyReported),
        Err(error) => return Err(ApiError::Db(error)),
    }

    let row = find(pool, &id).await?.ok_or(ApiError::NotFound)?;
    Ok(row.into())
}

/// 举报作品（契约 v4.0）：同一用户对同一作品只允许一条 pending。
pub async fn create_work_report(
    pool: &PgPool,
    reporter_id: &str,
    work_id: &str,
    reason: &str,
) -> Result<Report, ApiError> {
    let reason = validate_reason(reason)?;
    crate::works::ensure_exists(pool, work_id).await?;

    let id = format!("r_{}", uuid::Uuid::new_v4().simple());
    let result = sqlx::query(
        "INSERT INTO reports (id, reporter_id, target_type, target_id, reason) \
         VALUES ($1, $2, 'work', $3, $4)",
    )
    .bind(&id)
    .bind(reporter_id)
    .bind(work_id)
    .bind(&reason)
    .execute(pool)
    .await;

    match result {
        Ok(_) => {}
        Err(error) if is_unique_violation(&error) => return Err(ApiError::AlreadyReported),
        Err(error) => return Err(ApiError::Db(error)),
    }

    let row = find(pool, &id).await?.ok_or(ApiError::NotFound)?;
    Ok(row.into())
}

/// 运营列表：按状态过滤，创建时间倒序（keyset 分页）。
pub async fn list(
    pool: &PgPool,
    status: ReportStatus,
    limit: Option<i64>,
    before: Option<(&OffsetDateTime, &str)>,
) -> Result<Vec<ReportRow>, sqlx::Error> {
    let (at, id) = match before {
        Some((at, id)) => (Some(*at), Some(id)),
        None => (None, None),
    };
    sqlx::query_as::<_, ReportRow>(
        "SELECT * FROM reports \
         WHERE status = $1 \
           AND ($2::timestamptz IS NULL OR (created_at, id) < ($2, $3::text)) \
         ORDER BY created_at DESC, id DESC \
         LIMIT $4",
    )
    .bind(status)
    .bind(at)
    .bind(id)
    .bind(limit)
    .fetch_all(pool)
    .await
}

/// 解析举报游标：举报 id → 创建时间。
pub async fn cursor_time(
    pool: &PgPool,
    report_id: &str,
) -> Result<Option<OffsetDateTime>, sqlx::Error> {
    sqlx::query_scalar::<_, OffsetDateTime>("SELECT created_at FROM reports WHERE id = $1")
        .bind(report_id)
        .fetch_optional(pool)
        .await
}

/// 处理举报：`dismiss` 忽略，`delete_comment` 删除被举报评论（级联回复）。
pub async fn resolve(
    pool: &PgPool,
    report_id: &str,
    decision: &str,
    note: Option<&str>,
) -> Result<Report, ApiError> {
    let status = match decision {
        "dismiss" => ReportStatus::Dismissed,
        "delete_comment" | "delete_work" => ReportStatus::Resolved,
        _ => {
            return Err(ApiError::Invalid(
                "decision 只能是 dismiss / delete_comment / delete_work",
            ));
        }
    };
    let note = note.map(str::trim).filter(|value| !value.is_empty());
    if let Some(note) = note
        && note.chars().count() > MAX_NOTE_CHARS
    {
        return Err(ApiError::Invalid("note 最多 200 字"));
    }

    let mut tx = pool.begin().await?;
    let report = sqlx::query_as::<_, ReportRow>("SELECT * FROM reports WHERE id = $1 FOR UPDATE")
        .bind(report_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(ApiError::NotFound)?;

    if report.status != ReportStatus::Pending {
        return Err(ApiError::AlreadyResolved);
    }

    // 决定必须与举报对象匹配
    match (decision, report.target_type.as_str()) {
        ("delete_comment", "comment") => {
            crate::comments::remove_for_moderation_in_tx(&mut tx, &report.target_id).await?;
        }
        ("delete_work", "work") => {
            crate::works::soft_delete_in_tx(&mut tx, &report.target_id).await?;
        }
        ("delete_comment", _) => {
            return Err(ApiError::Invalid("举报对象不是评论，不能用 delete_comment"));
        }
        ("delete_work", _) => {
            return Err(ApiError::Invalid("举报对象不是作品，不能用 delete_work"));
        }
        _ => {}
    }

    sqlx::query("UPDATE reports SET status = $2, reviewed_at = now(), note = $3 WHERE id = $1")
        .bind(report_id)
        .bind(status)
        .bind(note)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;
    let row = find(pool, report_id).await?.ok_or(ApiError::NotFound)?;
    Ok(row.into())
}

async fn find(pool: &PgPool, id: &str) -> Result<Option<ReportRow>, sqlx::Error> {
    sqlx::query_as::<_, ReportRow>("SELECT * FROM reports WHERE id = $1")
        .bind(id)
        .fetch_optional(pool)
        .await
}

fn validate_reason(reason: &str) -> Result<String, ApiError> {
    let reason = reason.trim();
    let length = reason.chars().count();
    if !(1..=MAX_REASON_CHARS).contains(&length) {
        return Err(ApiError::Invalid("举报理由需 1–200 字"));
    }
    if reason
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(ApiError::Invalid("举报理由包含非法字符"));
    }
    Ok(reason.to_owned())
}

fn is_unique_violation(error: &sqlx::Error) -> bool {
    matches!(error, sqlx::Error::Database(db) if db.is_unique_violation())
}

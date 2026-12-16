//! 举报：创建（评论）、运营列表、处理（契约 v3.0）。

use std::collections::HashMap;

use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;

use crate::api::dto::{Report, ReportStatus, ReportTarget};
use crate::error::ApiError;

pub const MAX_REASON_CHARS: usize = 200;
pub const MAX_NOTE_CHARS: usize = 200;

pub mod handler;

#[derive(Debug, Clone, FromRow)]
pub struct ReportRow {
    pub id: String,
    pub community_id: String,
    pub target_type: String,
    pub target_id: String,
    pub reason: String,
    pub status: ReportStatus,
    pub created_at: OffsetDateTime,
    pub reviewed_at: Option<OffsetDateTime>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, FromRow)]
struct WorkTargetRow {
    id: String,
    title: String,
    body: String,
    author_id: String,
}

#[derive(Debug, Clone, FromRow)]
struct CommentTargetRow {
    id: String,
    work_id: String,
    body: String,
    author_id: String,
    work_title: Option<String>,
}

/// 为举报补充目标摘要（作品标题/摘要/作者；评论正文/所属作品/作者）。
pub async fn hydrate(pool: &PgPool, rows: Vec<ReportRow>) -> Result<Vec<Report>, sqlx::Error> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let work_ids: Vec<String> = rows
        .iter()
        .filter(|row| row.target_type == "work")
        .map(|row| row.target_id.clone())
        .collect();
    let comment_ids: Vec<String> = rows
        .iter()
        .filter(|row| row.target_type == "comment")
        .map(|row| row.target_id.clone())
        .collect();
    let works: HashMap<String, WorkTargetRow> = if work_ids.is_empty() {
        HashMap::new()
    } else {
        sqlx::query_as::<_, WorkTargetRow>(
            "SELECT id, title, body, author_id FROM works WHERE id = ANY($1)",
        )
        .bind(&work_ids)
        .fetch_all(pool)
        .await?
        .into_iter()
        .map(|row| (row.id.clone(), row))
        .collect()
    };
    let comments: HashMap<String, CommentTargetRow> = if comment_ids.is_empty() {
        HashMap::new()
    } else {
        sqlx::query_as::<_, CommentTargetRow>(
            "SELECT c.id, c.work_id, c.body, c.author_id, w.title AS work_title \
             FROM comments c LEFT JOIN works w ON w.id = c.work_id WHERE c.id = ANY($1)",
        )
        .bind(&comment_ids)
        .fetch_all(pool)
        .await?
        .into_iter()
        .map(|row| (row.id.clone(), row))
        .collect()
    };

    Ok(rows
        .into_iter()
        .map(|row| {
            let target = if row.target_type == "work" {
                works.get(&row.target_id).map(|work| ReportTarget {
                    target_type: "work".to_owned(),
                    work_id: Some(work.id.clone()),
                    work_title: Some(work.title.clone()),
                    author_id: Some(work.author_id.clone()),
                    body: None,
                    excerpt: Some(crate::works::excerpt(&work.body)),
                })
            } else if row.target_type == "comment" {
                comments.get(&row.target_id).map(|comment| ReportTarget {
                    target_type: "comment".to_owned(),
                    work_id: Some(comment.work_id.clone()),
                    work_title: comment.work_title.clone(),
                    author_id: Some(comment.author_id.clone()),
                    body: Some(comment.body.clone()),
                    excerpt: None,
                })
            } else {
                None
            };
            Report {
                id: row.id,
                community_id: row.community_id,
                target_type: row.target_type,
                target_id: row.target_id,
                reason: row.reason,
                status: row.status,
                created_at: row.created_at,
                reviewed_at: row.reviewed_at,
                note: row.note,
                target,
            }
        })
        .collect())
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
    let community_id: Option<String> = sqlx::query_scalar(
        "SELECT w.community_id FROM comments c JOIN works w ON w.id = c.work_id WHERE c.id = $1",
    )
    .bind(comment_id)
    .fetch_optional(pool)
    .await?;
    let community_id = community_id.ok_or(ApiError::NotFound)?;

    let id = format!("r_{}", uuid::Uuid::new_v4().simple());
    let result = sqlx::query(
        "INSERT INTO reports (id, reporter_id, community_id, target_type, target_id, reason) \
         VALUES ($1, $2, $3, 'comment', $4, $5)",
    )
    .bind(&id)
    .bind(reporter_id)
    .bind(&community_id)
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
    let mut reports = hydrate(pool, vec![row]).await?;
    reports.pop().ok_or(ApiError::NotFound)
}

/// 举报作品（契约 v4.0）：同一用户对同一作品只允许一条 pending。
pub async fn create_work_report(
    pool: &PgPool,
    reporter_id: &str,
    work_id: &str,
    reason: &str,
) -> Result<Report, ApiError> {
    let reason = validate_reason(reason)?;
    let work = crate::works::find_work(pool, work_id)
        .await?
        .ok_or(ApiError::NotFound)?;
    let community_id = work.community_id;

    let id = format!("r_{}", uuid::Uuid::new_v4().simple());
    let result = sqlx::query(
        "INSERT INTO reports (id, reporter_id, community_id, target_type, target_id, reason) \
         VALUES ($1, $2, $3, 'work', $4, $5)",
    )
    .bind(&id)
    .bind(reporter_id)
    .bind(&community_id)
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
    let mut reports = hydrate(pool, vec![row]).await?;
    reports.pop().ok_or(ApiError::NotFound)
}

/// 运营列表：按状态过滤，创建时间倒序（keyset 分页）。
pub async fn list(
    pool: &PgPool,
    status: ReportStatus,
    community_id: Option<&str>,
    allowed_communities: Option<&[String]>,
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
           AND ($2::text IS NULL OR community_id = $2) \
           AND ($3::text[] IS NULL OR community_id = ANY($3)) \
           AND ($4::timestamptz IS NULL OR (created_at, id) < ($4, $5::text)) \
         ORDER BY created_at DESC, id DESC \
         LIMIT $6",
    )
    .bind(status)
    .bind(community_id)
    .bind(allowed_communities.map(|values| values.to_vec()))
    .bind(at)
    .bind(id)
    .bind(limit)
    .fetch_all(pool)
    .await
}

/// 举报所属社区（用于审核权限校验）；不存在返回 `None`。
pub async fn report_community(
    pool: &PgPool,
    report_id: &str,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT community_id FROM reports WHERE id = $1")
        .bind(report_id)
        .fetch_optional(pool)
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
    let mut reports = hydrate(pool, vec![row]).await?;
    reports.pop().ok_or(ApiError::NotFound)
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

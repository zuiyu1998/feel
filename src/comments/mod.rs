//! 评论领域：两级楼中楼、删除级联、字符数校验、计数回填。
//!
//! 规则见契约 `business-rules.md §4` 与设计文档 §5.4。

use std::collections::HashMap;

use sqlx::postgres::PgConnection;
use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;

use crate::api::dto::{Comment, CommentThread};
use crate::error::ApiError;
use crate::users::{self, UserRow};

pub mod handler;

/// 评论正文上限（Unicode 标量计数，G-13）。
pub const MAX_BODY_CHARS: usize = 200;

#[derive(Debug, Clone, FromRow)]
pub struct CommentRow {
    pub id: String,
    pub work_id: String,
    pub author_id: String,
    pub parent_id: Option<String>,
    pub reply_to_user_id: Option<String>,
    pub reply_to_nickname: Option<String>,
    pub body: String,
    pub created_at: OffsetDateTime,
}

#[derive(Debug, Clone, FromRow)]
struct ParentRow {
    id: String,
    work_id: String,
    author_id: String,
    parent_id: Option<String>,
    nickname: String,
}

fn to_dto(row: &CommentRow, author: &UserRow) -> Comment {
    Comment {
        id: row.id.clone(),
        article_id: row.work_id.clone(),
        author_id: row.author_id.clone(),
        parent_id: row.parent_id.clone(),
        reply_to_user_id: row.reply_to_user_id.clone(),
        reply_to_nickname: row.reply_to_nickname.clone(),
        body: row.body.clone(),
        created_at: row.created_at,
        author: author.clone().into_dto(),
    }
}

/// 评论列表：一级按时间倒序，回复按时间正序（§5.4）。
pub async fn list_threads(
    pool: &PgPool,
    work_id: &str,
    limit: Option<i64>,
    before: Option<(&OffsetDateTime, &str)>,
) -> Result<Vec<CommentThread>, sqlx::Error> {
    let (at, id) = match before {
        Some((at, id)) => (Some(*at), Some(id)),
        None => (None, None),
    };
    let roots = sqlx::query_as::<_, CommentRow>(
        "SELECT * FROM comments \
         WHERE work_id = $1 AND parent_id IS NULL \
           AND ($2::timestamptz IS NULL OR (created_at, id) < ($2, $3::text)) \
         ORDER BY created_at DESC, id DESC \
         LIMIT $4",
    )
    .bind(work_id)
    .bind(at)
    .bind(id)
    .bind(limit)
    .fetch_all(pool)
    .await?;

    let root_ids: Vec<String> = roots.iter().map(|root| root.id.clone()).collect();
    let replies = if root_ids.is_empty() {
        Vec::new()
    } else {
        sqlx::query_as::<_, CommentRow>(
            "SELECT * FROM comments WHERE parent_id = ANY($1) \
             ORDER BY created_at ASC, id",
        )
        .bind(&root_ids)
        .fetch_all(pool)
        .await?
    };

    let mut author_ids: Vec<String> = roots
        .iter()
        .chain(replies.iter())
        .map(|comment| comment.author_id.clone())
        .collect();
    author_ids.sort();
    author_ids.dedup();
    let authors: HashMap<String, UserRow> = users::find_many(pool, &author_ids).await?;

    let mut threads = Vec::with_capacity(roots.len());
    for root in &roots {
        let author = authors
            .get(&root.author_id)
            .ok_or(sqlx::Error::RowNotFound)?;
        let thread_replies = replies
            .iter()
            .filter(|reply| reply.parent_id.as_deref() == Some(root.id.as_str()))
            .map(|reply| {
                let reply_author = authors
                    .get(&reply.author_id)
                    .ok_or(sqlx::Error::RowNotFound)?;
                Ok(to_dto(reply, reply_author))
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()?;
        threads.push(CommentThread {
            comment: to_dto(root, author),
            replies: thread_replies,
        });
    }
    Ok(threads)
}

/// 解析评论游标：一级评论 id → 创建时间。
pub async fn cursor_time(
    pool: &PgPool,
    work_id: &str,
    comment_id: &str,
) -> Result<Option<OffsetDateTime>, sqlx::Error> {
    sqlx::query_scalar::<_, OffsetDateTime>(
        "SELECT created_at FROM comments \
         WHERE id = $1 AND work_id = $2 AND parent_id IS NULL",
    )
    .bind(comment_id)
    .bind(work_id)
    .fetch_optional(pool)
    .await
}

/// 发表评论或回复。
///
/// - 正文去首尾空白后 1–200 字（G-13），空 → `comment_empty`，超长 → `comment_too_long`；
/// - 回复的回复归一化到一级评论下，`replyTo*` 记录被回复者（§5.4）；
/// - 计数按明细回填，避免增量漂移。
pub async fn create(
    pool: &PgPool,
    work_id: &str,
    author_id: &str,
    body: &str,
    parent_id: Option<&str>,
) -> Result<Comment, ApiError> {
    let body = body.trim();
    let length = body.chars().count();
    if length == 0 {
        return Err(ApiError::CommentEmpty);
    }
    if length > MAX_BODY_CHARS {
        return Err(ApiError::CommentTooLong);
    }
    // 控制字符（含 NUL）无法写入 PostgreSQL text，且不是正常评论内容
    if body
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(ApiError::Invalid("评论包含非法字符"));
    }

    let mut tx = pool.begin().await?;

    let (root_id, reply_to) = match parent_id {
        None => (None, None),
        Some(parent_id) => {
            let parent = sqlx::query_as::<_, ParentRow>(
                "SELECT c.id, c.work_id, c.author_id, c.parent_id, u.nickname \
                 FROM comments c JOIN users u ON u.id = c.author_id \
                 WHERE c.id = $1",
            )
            .bind(parent_id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(ApiError::NotFound)?;

            if parent.work_id != work_id {
                return Err(ApiError::NotFound);
            }

            match parent.parent_id {
                // 直接回复一级评论：挂在它下面，不需要「回复 @」
                None => (Some(parent.id), None),
                // 回复某条回复：仍挂到根评论，记录被回复者
                Some(root_id) => {
                    let reply_to = Some((parent.author_id.clone(), parent.nickname.clone()));
                    (Some(root_id), reply_to)
                }
            }
        }
    };

    let id = format!("c_{}", uuid::Uuid::new_v4().simple());
    sqlx::query(
        "INSERT INTO comments (id, work_id, author_id, parent_id, reply_to_user_id, \
                               reply_to_nickname, body) \
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(&id)
    .bind(work_id)
    .bind(author_id)
    .bind(&root_id)
    .bind(reply_to.as_ref().map(|(user_id, _)| user_id.clone()))
    .bind(reply_to.as_ref().map(|(_, nickname)| nickname.clone()))
    .bind(body)
    .execute(&mut *tx)
    .await?;

    let mut affected = vec![author_id.to_owned()];
    if let Some(root_id) = &root_id {
        let root_author =
            sqlx::query_scalar::<_, String>("SELECT author_id FROM comments WHERE id = $1")
                .bind(root_id)
                .fetch_optional(&mut *tx)
                .await?;
        if let Some(root_author) = root_author {
            affected.push(root_author);
        }
    }
    recount(&mut tx, &affected).await?;
    tx.commit().await?;

    let row = sqlx::query_as::<_, CommentRow>("SELECT * FROM comments WHERE id = $1")
        .bind(&id)
        .fetch_one(pool)
        .await?;
    let author = users::find_by_id(pool, author_id)
        .await?
        .ok_or(ApiError::NotFound)?;
    Ok(to_dto(&row, &author))
}

/// 删除自己的评论；一级评论级联删除回复。他人评论返回 `403 forbidden`。
pub async fn delete(pool: &PgPool, comment_id: &str, user_id: &str) -> Result<(), ApiError> {
    let mut tx = pool.begin().await?;

    let comment = sqlx::query_as::<_, CommentRow>("SELECT * FROM comments WHERE id = $1")
        .bind(comment_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(ApiError::NotFound)?;

    if comment.author_id != user_id {
        return Err(ApiError::Forbidden);
    }

    // 删除前收集可能受影响的作者（自己 + 将被级联删除的回复作者）
    let affected: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT author_id FROM comments WHERE id = $1 OR parent_id = $1",
    )
    .bind(comment_id)
    .fetch_all(&mut *tx)
    .await?;

    sqlx::query("DELETE FROM comments WHERE id = $1")
        .bind(comment_id)
        .execute(&mut *tx)
        .await?;

    recount(&mut tx, &affected).await?;
    tx.commit().await?;
    Ok(())
}

/// 按明细回填 `comment_count` / `replies_received`，避免增量维护漂移。
///
/// `replies_received` = 我的一级评论收到的回复总数（回复的回复也挂在根评论下）。
async fn recount(conn: &mut PgConnection, user_ids: &[String]) -> Result<(), sqlx::Error> {
    if user_ids.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "UPDATE users u SET \
             comment_count = (SELECT count(*)::integer FROM comments c WHERE c.author_id = u.id), \
             replies_received = ( \
                 SELECT count(*)::integer FROM comments r \
                 JOIN comments root ON r.parent_id = root.id \
                 WHERE root.author_id = u.id \
             ) \
         WHERE u.id = ANY($1)",
    )
    .bind(user_ids)
    .execute(conn)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn max_body_chars_is_200() {
        assert_eq!(MAX_BODY_CHARS, 200);
    }

    #[test]
    fn counts_unicode_scalars_not_bytes() {
        // 200 个中文字符在字节层面是 600 字节，按 Unicode 标量才是 200
        let body = "好".repeat(MAX_BODY_CHARS);
        assert_eq!(body.len(), 600);
        assert_eq!(body.chars().count(), MAX_BODY_CHARS);
    }
}

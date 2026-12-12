//! 评论 HTTP handler（M3）。

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;

use crate::api::ApiJson;
use crate::api::AppState;
use crate::api::PathId;
use crate::api::dto::{AddCommentRequest, Comment, CommentThread};
use crate::auth::AuthUser;
use crate::comments;
use crate::error::ApiError;
use crate::works;

/// `GET /works/{id}/comments`：游客可读；一级倒序 + 回复正序。
pub async fn list_comments(
    State(state): State<AppState>,
    PathId(work_id): PathId,
) -> Result<Json<Vec<CommentThread>>, ApiError> {
    works::require_published(&state.pool, &work_id).await?;
    Ok(Json(comments::list_threads(&state.pool, &work_id).await?))
}

/// `POST /works/{id}/comments`：发表评论 / 回复，返回 201 与新评论。
pub async fn add_comment(
    State(state): State<AppState>,
    PathId(work_id): PathId,
    AuthUser(user): AuthUser,
    ApiJson(request): ApiJson<AddCommentRequest>,
) -> Result<(StatusCode, Json<Comment>), ApiError> {
    works::require_published(&state.pool, &work_id).await?;
    let comment = comments::create(
        &state.pool,
        &work_id,
        &user.id,
        &request.body,
        request.parent_id.as_deref(),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(comment)))
}

/// `DELETE /comments/{id}`：只能删自己的；一级评论级联删除回复。
pub async fn delete_comment(
    State(state): State<AppState>,
    PathId(id): PathId,
    AuthUser(user): AuthUser,
) -> Result<StatusCode, ApiError> {
    comments::delete(&state.pool, &id, &user.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

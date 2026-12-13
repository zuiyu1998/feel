//! 评论 HTTP handler（M3）。

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;

use crate::api::ApiJson;
use crate::api::AppState;
use crate::api::PathId;
use crate::api::cursor::PageQuery;
use crate::api::dto::{
    AddCommentRequest, Comment, CommentLikeState, CommentThread, CreateReportRequest, Report,
    UpdateCommentRequest,
};
use crate::auth::{AuthUser, MaybeUser};
use crate::comments;
use crate::error::ApiError;
use crate::reports;
use crate::works;

/// `GET /works/{id}/comments`：游客可读；一级倒序 + 回复正序，可选 keyset 分页。
pub async fn list_comments(
    State(state): State<AppState>,
    PathId(work_id): PathId,
    query: PageQuery,
    MaybeUser(viewer): MaybeUser,
) -> Result<Json<Vec<CommentThread>>, ApiError> {
    works::require_published(&state.pool, &work_id).await?;
    // 不传 limit/cursor 时保持原行为（全量）
    let limit = query.limit(None)?;
    let before = match query.cursor_id() {
        Some(id) => match comments::cursor_time(&state.pool, &work_id, id).await? {
            Some(at) => Some((at, id.to_owned())),
            None => return Ok(Json(Vec::new())),
        },
        None => None,
    };
    Ok(Json(
        comments::list_threads(
            &state.pool,
            &work_id,
            limit,
            before.as_ref().map(|(at, id)| (at, id.as_str())),
            viewer.as_ref().map(|user| user.id.as_str()),
        )
        .await?,
    ))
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

/// `PATCH /comments/{id}`：作者编辑（写入 `editedAt`）。
pub async fn update_comment(
    State(state): State<AppState>,
    PathId(id): PathId,
    AuthUser(user): AuthUser,
    ApiJson(request): ApiJson<UpdateCommentRequest>,
) -> Result<Json<Comment>, ApiError> {
    let comment = comments::update_body(&state.pool, &id, &user.id, &request.body).await?;
    Ok(Json(comment))
}

/// `PUT /comments/{id}/like`：幂等点赞切换。
pub async fn toggle_comment_like(
    State(state): State<AppState>,
    PathId(id): PathId,
    AuthUser(user): AuthUser,
) -> Result<Json<CommentLikeState>, ApiError> {
    let liked = comments::toggle_like(&state.pool, &id, &user.id).await?;
    Ok(Json(CommentLikeState { liked }))
}

/// `POST /comments/{id}/reports`：举报评论。
pub async fn report_comment(
    State(state): State<AppState>,
    PathId(id): PathId,
    AuthUser(user): AuthUser,
    ApiJson(request): ApiJson<CreateReportRequest>,
) -> Result<(StatusCode, Json<Report>), ApiError> {
    let report =
        reports::create_comment_report(&state.pool, &user.id, &id, &request.reason).await?;
    Ok((StatusCode::CREATED, Json(report)))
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

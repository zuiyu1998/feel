//! 第一印象与反馈的 HTTP handler（M4）。

use axum::Json;
use axum::extract::State;

use crate::api::ApiJson;
use crate::api::AppState;
use crate::api::PathId;
use crate::api::dto::{PersonDetail, ReactionRequest, ReactionResult};
use crate::auth::{AuthUser, MaybeUser};
use crate::error::ApiError;
use crate::reactions::{self, ReactionKind};

/// `GET /users/{id}`：第一印象，游客可读。
pub async fn get_person(
    State(state): State<AppState>,
    PathId(id): PathId,
    MaybeUser(user): MaybeUser,
) -> Result<Json<PersonDetail>, ApiError> {
    let viewer = user.as_ref().map(|user| user.id.as_str());
    match reactions::person_detail(&state.pool, &id, viewer).await? {
        Some(detail) => Ok(Json(detail)),
        None => Err(ApiError::NotFound),
    }
}

/// `POST /users/{id}/reactions`：三档反馈，双向 feel/want 即连接。
pub async fn post_reaction(
    State(state): State<AppState>,
    PathId(id): PathId,
    AuthUser(user): AuthUser,
    ApiJson(request): ApiJson<ReactionRequest>,
) -> Result<Json<ReactionResult>, ApiError> {
    let kind = ReactionKind::parse(&request.kind)
        .ok_or(ApiError::Invalid("反馈类型只能是 feel / want / pass"))?;
    let connected = reactions::react(&state.pool, &user.id, &id, kind).await?;
    Ok(Json(ReactionResult { connected }))
}

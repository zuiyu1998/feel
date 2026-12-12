//! 徽章详情 HTTP handler（M5）。

use axum::Json;
use axum::extract::State;

use crate::api::AppState;
use crate::api::PathId;
use crate::api::dto::BadgeDetail;
use crate::badges;
use crate::error::ApiError;

/// `GET /badges/{grantId}`：徽章 + 规则 + 证据作品 + 派发快照。
pub async fn get_badge_detail(
    State(state): State<AppState>,
    PathId(grant_id): PathId,
) -> Result<Json<BadgeDetail>, ApiError> {
    match badges::detail(&state.pool, &grant_id).await? {
        Some(detail) => Ok(Json(detail)),
        None => Err(ApiError::NotFound),
    }
}

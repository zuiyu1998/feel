//! 动态流 HTTP handler（M6）。

use axum::Json;
use axum::extract::State;

use crate::activity;
use crate::api::AppState;
use crate::api::dto::ActivityEvent;
use crate::auth::AuthUser;
use crate::error::ApiError;

/// `GET /activity`：相关人的作品发布与徽章派发，时间倒序最多 30 条。
pub async fn feed(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
) -> Result<Json<Vec<ActivityEvent>>, ApiError> {
    Ok(Json(activity::feed(&state.pool, &user.id).await?))
}

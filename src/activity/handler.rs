//! 动态流 HTTP handler（M6）。

use axum::Json;
use axum::extract::State;

use crate::activity;
use crate::api::AppState;
use crate::api::cursor::PageQuery;
use crate::api::dto::ActivityEvent;
use crate::auth::AuthUser;
use crate::error::ApiError;

/// `GET /activity`：相关人的作品发布与徽章派发，时间倒序，可 keyset 分页。
pub async fn feed(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    query: PageQuery,
) -> Result<Json<Vec<ActivityEvent>>, ApiError> {
    let limit = query.limit(Some(activity::ACTIVITY_LIMIT))?;
    let before = match query.cursor_id() {
        Some(id) => match activity::cursor_time(id, &state.pool).await? {
            Some(at) => Some((at, id.to_owned())),
            None => return Ok(Json(Vec::new())),
        },
        None => None,
    };
    Ok(Json(
        activity::feed(
            &state.pool,
            &user.id,
            limit,
            before.as_ref().map(|(at, id)| (at, id.as_str())),
        )
        .await?,
    ))
}

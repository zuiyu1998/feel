//! 动态流 HTTP handler（M6）。

use axum::Json;
use axum::extract::{RawQuery, State};

use crate::activity;
use crate::api::AppState;
use crate::api::cursor::{page_from_pairs, parse_query, query_value};
use crate::api::dto::ActivityEvent;
use crate::auth::AuthUser;
use crate::error::ApiError;

/// `GET /activity`：相关人的作品发布与徽章派发，时间倒序，可 keyset 分页。
pub async fn feed(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    RawQuery(raw): RawQuery,
) -> Result<Json<Vec<ActivityEvent>>, ApiError> {
    let pairs = parse_query(raw.as_deref());
    let community_id = match query_value(&pairs, "communityId") {
        Some(Some(value)) if !value.is_empty() => {
            if value.chars().count() > 200 || value.chars().any(char::is_control) {
                return Err(ApiError::Invalid("communityId 不合法"));
            }
            Some(value)
        }
        _ => None,
    };
    let page = page_from_pairs(&pairs)?;
    let limit = page.limit(Some(activity::ACTIVITY_LIMIT))?;
    let before = match page.cursor_id() {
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
            community_id.as_deref(),
            limit,
            before.as_ref().map(|(at, id)| (at, id.as_str())),
        )
        .await?,
    ))
}

//! 用户资料与我的主页 HTTP handler（M4）。

use axum::Json;
use axum::extract::{RawQuery, State};
use axum::http::StatusCode;

use crate::api::ApiJson;
use crate::api::AppState;
use crate::api::cursor::{page_from_pairs, parse_query, query_value};
use crate::api::dto::{Badge, MyProfile, UpdateProfileRequest, User};
use crate::auth::{AuthUser, Operator};
use crate::badges;
use crate::error::ApiError;
use crate::users;

/// `preview` = 影响力前 3（A-02），`wall` = 前 20。
const PREVIEW_BADGES: usize = 3;

/// `GET /me`：资料 + 徽章预览/墙 + 统计汇总。
pub async fn get_me(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
) -> Result<Json<MyProfile>, ApiError> {
    let rows = badges::for_user(&state.pool, &user.id, badges::MAX_BADGES).await?;
    let wall: Vec<Badge> = rows.into_iter().map(Badge::from).collect();
    let preview: Vec<Badge> = wall.iter().take(PREVIEW_BADGES).cloned().collect();
    let stats = users::profile_stats(&state.pool, &user.id).await?;

    Ok(Json(MyProfile {
        user: user.into_dto(),
        preview,
        wall,
        stats,
    }))
}

/// `GET /me/badges`：我的徽章，影响力降序、最多 20。
pub async fn my_badges(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
) -> Result<Json<Vec<Badge>>, ApiError> {
    let rows = badges::for_user(&state.pool, &user.id, badges::MAX_BADGES).await?;
    Ok(Json(rows.into_iter().map(Badge::from).collect()))
}

/// `GET /moderation/users?role=&limit=&cursor=`：用户列表（需 `roles:manage`，即 operator）。
pub async fn list_users(
    State(state): State<AppState>,
    Operator(_operator): Operator,
    RawQuery(raw): RawQuery,
) -> Result<Json<Vec<User>>, ApiError> {
    let pairs = parse_query(raw.as_deref());
    let role = match query_value(&pairs, "role") {
        Some(Some(value)) if !value.is_empty() => Some(
            users::UserRole::parse(value.as_str()).ok_or(ApiError::Invalid(
                "role 只能是 member / moderator / operator",
            ))?,
        ),
        _ => None,
    };

    let query = page_from_pairs(&pairs)?;
    let limit = query.limit(Some(50))?.unwrap_or(50);
    let before = match query.cursor_id() {
        Some(id) => match users::cursor_time(&state.pool, id).await? {
            Some(at) => Some((at, id.to_owned())),
            None => return Ok(Json(Vec::new())),
        },
        None => None,
    };

    let rows = users::list(
        &state.pool,
        role,
        limit,
        before.as_ref().map(|(at, id)| (*at, id.as_str())),
    )
    .await?;
    Ok(Json(rows.into_iter().map(User::from).collect()))
}

/// `DELETE /me`：注销当前账号（匿名化 + 失效会话 + 软删除作品）。
pub async fn delete_me(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
) -> Result<StatusCode, ApiError> {
    users::delete_account(&state.pool, &user.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `PATCH /me`：昵称 2–20、全局唯一、30 天限改一次；头像颜色白名单。
pub async fn update_me(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    ApiJson(request): ApiJson<UpdateProfileRequest>,
) -> Result<Json<User>, ApiError> {
    let updated =
        users::update_profile(&state.pool, &user, &request.nickname, &request.avatar_color).await?;
    Ok(Json(updated.into_dto()))
}

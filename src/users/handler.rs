//! 用户资料与我的主页 HTTP handler（M4）。

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;

use crate::api::ApiJson;
use crate::api::AppState;
use crate::api::dto::{Badge, MyProfile, UpdateProfileRequest, User};
use crate::auth::AuthUser;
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

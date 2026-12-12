//! 作品相关的 HTTP handler（M2：社区列表、推荐、详情、UV、收藏、点赞）。

use axum::Json;
use axum::extract::{Path, State};

use crate::api::AppState;
use crate::api::dto::{CommunityMember, LikeState, SaveState, ViewCounted, Work, WorkView};
use crate::auth::{AuthUser, MaybeUser};
use crate::error::ApiError;
use crate::works::{self, WorkStatus};

/// `GET /community/members`：游客可读，登录后不含自己。
pub async fn community_members(
    State(state): State<AppState>,
    MaybeUser(user): MaybeUser,
) -> Result<Json<Vec<CommunityMember>>, ApiError> {
    let viewer = user.as_ref().map(|user| user.id.as_str());
    let members = works::community_members(&state.pool, viewer, works::MEMBERS_LIMIT).await?;
    Ok(Json(
        members.into_iter().map(CommunityMember::from).collect(),
    ))
}

/// `GET /community/works`：已发布，按发布时间倒序。
pub async fn community_works(State(state): State<AppState>) -> Result<Json<Vec<Work>>, ApiError> {
    let works = works::published_works(&state.pool, works::COMMUNITY_LIMIT).await?;
    Ok(Json(works.into_iter().map(Work::from).collect()))
}

/// `GET /community/works/recommended`：热度 = 去重阅读 + 收藏 × 5。
pub async fn recommended_works(State(state): State<AppState>) -> Result<Json<Vec<Work>>, ApiError> {
    let works = works::recommended_works(&state.pool, works::RECOMMENDED_LIMIT).await?;
    Ok(Json(works.into_iter().map(Work::from).collect()))
}

/// `GET /me/works`：我的已发布作品。
pub async fn my_works(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
) -> Result<Json<Vec<Work>>, ApiError> {
    let works = works::my_works(&state.pool, &user.id, works::MY_WORKS_LIMIT).await?;
    Ok(Json(works.into_iter().map(Work::from).collect()))
}

/// `GET /works/{id}`：详情；草稿对非作者按 404 处理（A-03）。
pub async fn get_work(
    State(state): State<AppState>,
    Path(id): Path<String>,
    MaybeUser(user): MaybeUser,
) -> Result<Json<WorkView>, ApiError> {
    let viewer = user.as_ref().map(|user| user.id.as_str());
    match works::work_view(&state.pool, &id, viewer).await? {
        Some(view) => Ok(Json(view)),
        None => Err(ApiError::NotFound),
    }
}

/// `POST /works/{id}/views`：总阅读 +1，UV 同账号同天只计一次。
///
/// 游客也可以上报（A-04）：计入总阅读，但 `counted = false`。
pub async fn record_view(
    State(state): State<AppState>,
    Path(id): Path<String>,
    MaybeUser(user): MaybeUser,
) -> Result<Json<ViewCounted>, ApiError> {
    require_published(&state, &id).await?;
    let viewer = user.as_ref().map(|user| user.id.as_str());
    let counted = works::record_view(&state.pool, &id, viewer).await?;
    Ok(Json(ViewCounted { counted }))
}

/// `PUT /works/{id}/save`：幂等切换，需登录。
pub async fn toggle_save(
    State(state): State<AppState>,
    Path(id): Path<String>,
    AuthUser(user): AuthUser,
) -> Result<Json<SaveState>, ApiError> {
    require_published(&state, &id).await?;
    let saved = works::toggle_save(&state.pool, &id, &user.id).await?;
    Ok(Json(SaveState { saved }))
}

/// `PUT /works/{id}/like`：幂等切换，游客返回 401 `like_requires_login`。
pub async fn toggle_like(
    State(state): State<AppState>,
    Path(id): Path<String>,
    MaybeUser(user): MaybeUser,
) -> Result<Json<LikeState>, ApiError> {
    let Some(user) = user else {
        return Err(ApiError::LikeRequiresLogin);
    };
    require_published(&state, &id).await?;
    let liked = works::toggle_like(&state.pool, &id, &user.id).await?;
    Ok(Json(LikeState { liked }))
}

/// 统计类只作用于已发布作品：草稿对他人的写入也按不存在处理。
async fn require_published(state: &AppState, id: &str) -> Result<(), ApiError> {
    let Some(work) = works::find_work(&state.pool, id).await? else {
        return Err(ApiError::NotFound);
    };
    if work.status != WorkStatus::Published {
        return Err(ApiError::NotFound);
    }
    Ok(())
}

//! 社区 HTTP handler（契约 v5.0）。

use axum::Json;
use axum::extract::{Path, RawQuery, State};
use axum::http::StatusCode;

use crate::api::cursor::{page_from_pairs, parse_query, query_value};
use crate::api::dto::{
    ChangeCommunityRoleRequest, Community, CommunityMember, CommunityMembership, MyCommunity,
};
use crate::api::{ApiJson, AppState, PathId};
use crate::auth::{AuthUser, MaybeUser};
use crate::communities::{self, CommunityRole, MemberFilter};
use crate::error::ApiError;

/// `GET /communities/{id}`：社区详情（公开）。
pub async fn get_community(
    State(state): State<AppState>,
    PathId(id): PathId,
    MaybeUser(user): MaybeUser,
) -> Result<Json<Community>, ApiError> {
    let viewer = user.as_ref().map(|user| user.id.as_str());
    let row = communities::get_community(&state.pool, &id, viewer)
        .await?
        .ok_or(ApiError::NotFound)?;
    Ok(Json(row.into()))
}

/// `GET /communities/{id}/members?role=&q=&limit=&cursor=`：社区成员（公开）。
pub async fn list_members(
    State(state): State<AppState>,
    PathId(id): PathId,
    RawQuery(raw): RawQuery,
) -> Result<Json<Vec<CommunityMember>>, ApiError> {
    communities::ensure_exists(&state.pool, &id).await?;

    let pairs = parse_query(raw.as_deref());
    let role = match query_value(&pairs, "role") {
        Some(Some(value)) if !value.is_empty() => Some(CommunityRole::parse(&value).ok_or(
            ApiError::Invalid("role 只能是 owner / admin / moderator / member"),
        )?),
        _ => None,
    };
    let q = match query_value(&pairs, "q") {
        Some(Some(value)) => {
            if value.chars().count() > 50 {
                return Err(ApiError::Invalid("q 最多 50 个字符"));
            }
            // 控制字符（含 NUL）不能发给 PostgreSQL；按未传搜索词处理
            if value.chars().any(char::is_control) {
                None
            } else {
                let value = value.trim();
                if value.is_empty() {
                    None
                } else {
                    Some(value.to_owned())
                }
            }
        }
        _ => None,
    };
    let page = page_from_pairs(&pairs)?;
    let limit = page
        .limit(Some(communities::MEMBERS_LIMIT))?
        .unwrap_or(communities::MEMBERS_LIMIT);
    let before = match page.cursor_id() {
        Some(cursor) => match communities::member_cursor_time(&state.pool, &id, cursor).await? {
            Some(at) => Some((at, cursor.to_owned())),
            None => return Ok(Json(Vec::new())),
        },
        None => None,
    };

    let rows = communities::list_members(
        &state.pool,
        &id,
        MemberFilter {
            role,
            q: q.as_deref(),
            limit,
            before: before.as_ref().map(|(at, id)| (*at, id.as_str())),
            exclude_user: None,
        },
    )
    .await?;
    Ok(Json(rows.into_iter().map(CommunityMember::from).collect()))
}

/// `POST /communities/{id}/join`：加入社区（幂等）。
pub async fn join(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    PathId(id): PathId,
) -> Result<Json<CommunityMembership>, ApiError> {
    let row = communities::join(&state.pool, &id, &user.id).await?;
    Ok(Json(row.into()))
}

/// `DELETE /communities/{id}/join`：退出社区。
pub async fn leave(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    PathId(id): PathId,
) -> Result<StatusCode, ApiError> {
    communities::leave(&state.pool, &id, &user.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /me/communities`：我加入的社区。
pub async fn my_communities(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
) -> Result<Json<Vec<MyCommunity>>, ApiError> {
    let rows = communities::my_communities(&state.pool, &user.id).await?;
    Ok(Json(rows.into_iter().map(MyCommunity::from).collect()))
}

/// `PATCH /communities/{id}/members/{userId}/role`：设置社区成员角色。
pub async fn set_member_role(
    State(state): State<AppState>,
    AuthUser(actor): AuthUser,
    Path((community_id, target_user_id)): Path<(String, String)>,
    ApiJson(request): ApiJson<ChangeCommunityRoleRequest>,
) -> Result<Json<CommunityMember>, ApiError> {
    if !crate::api::is_valid_id(&community_id) || !crate::api::is_valid_id(&target_user_id) {
        return Err(ApiError::Invalid("id 不合法"));
    }
    let role = CommunityRole::parse(&request.role)
        .filter(|role| *role != CommunityRole::Owner)
        .ok_or(ApiError::Invalid("role 只能是 member / moderator / admin"))?;

    let row =
        communities::set_member_role(&state.pool, &community_id, &actor, &target_user_id, role)
            .await?;
    Ok(Json(row.into()))
}

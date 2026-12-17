//! 社区 HTTP handler（契约 v5.0）。

use axum::Json;
use axum::extract::{Path, RawQuery, State};
use axum::http::StatusCode;

use crate::api::cursor::{PageQuery, page_from_pairs, parse_query, query_value};
use crate::api::dto::{
    Announcement, BanMemberRequest, ChangeCommunityRoleRequest, Community, CommunityBadge,
    CommunityBadgeLevel, CommunityMember, CommunityMemberRanking, CommunityMemberXp,
    CommunityMembership, CommunityPin, CommunityRecommendation, CommunitySanction, CommunityStats,
    CommunityWorkRanking, CreateAnnouncementRequest, CreateCommunityRequest, CreatePinRequest,
    MuteMemberRequest, MyCommunity, MyCommunityBadge, SetMemberBadgeRequest, TransferOwnerRequest,
    UpdateAnnouncementRequest, UpdateBadgeLevelRequest, UpdateCommunityRequest,
};
use crate::api::{ApiJson, AppState, PathId};
use crate::auth::{AuthUser, MaybeUser};
use crate::communities::{
    self, CommunityInput, CommunityPatch, CommunityRole, LeaderboardWindow, MemberFilter, PinKind,
};
use crate::error::ApiError;
use crate::users::UserRow;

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
    let mut community: Community = row.into();
    community.latest_announcement = communities::latest_announcement(&state.pool, &id)
        .await?
        .map(Into::into);
    Ok(Json(community))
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

async fn ensure_manager(
    state: &AppState,
    community_id: &str,
    actor: &UserRow,
) -> Result<(), ApiError> {
    match communities::manager_role(&state.pool, community_id, actor).await? {
        Some(_) => Ok(()),
        None => Err(ApiError::Forbidden),
    }
}

/// `GET /communities?q=&limit=&cursor=`：社区列表（公开，创建时间倒序）。
pub async fn list_communities(
    State(state): State<AppState>,
    MaybeUser(user): MaybeUser,
    RawQuery(raw): RawQuery,
) -> Result<Json<Vec<Community>>, ApiError> {
    let pairs = parse_query(raw.as_deref());
    let q = match query_value(&pairs, "q") {
        Some(Some(value)) => {
            if value.chars().count() > 50 {
                return Err(ApiError::Invalid("q 最多 50 个字符"));
            }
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
        Some(cursor) => match communities::community_cursor_time(&state.pool, cursor).await? {
            Some(at) => Some((at, cursor.to_owned())),
            None => return Ok(Json(Vec::new())),
        },
        None => None,
    };
    let viewer = user.as_ref().map(|user| user.id.as_str());
    let rows = communities::list_communities(
        &state.pool,
        viewer,
        q.as_deref(),
        limit,
        before.as_ref().map(|(at, id)| (*at, id.as_str())),
    )
    .await?;
    Ok(Json(rows.into_iter().map(Community::from).collect()))
}

/// `POST /communities`：创建社区（创建者为 owner 并自动加入）。
pub async fn create_community(
    State(state): State<AppState>,
    AuthUser(actor): AuthUser,
    ApiJson(request): ApiJson<CreateCommunityRequest>,
) -> Result<(StatusCode, Json<Community>), ApiError> {
    let row = communities::create_community(
        &state.pool,
        &actor,
        CommunityInput {
            name: &request.name,
            description: request.description.as_deref(),
            avatar_color: request.avatar_color.as_deref(),
            rules: request.rules.as_deref(),
        },
        state.config.max_communities_per_user,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(row.into())))
}

/// `PATCH /communities/{id}`：编辑社区资料（owner/admin 或平台 operator）。
pub async fn update_community(
    State(state): State<AppState>,
    AuthUser(actor): AuthUser,
    PathId(id): PathId,
    ApiJson(request): ApiJson<UpdateCommunityRequest>,
) -> Result<Json<Community>, ApiError> {
    let row = communities::update_community(
        &state.pool,
        &id,
        &actor,
        CommunityPatch {
            name: request.name.as_deref(),
            description: request.description.as_deref(),
            avatar_color: request.avatar_color.as_deref(),
            rules: request.rules.as_deref(),
        },
    )
    .await?;
    Ok(Json(row.into()))
}

/// `GET /communities/{id}/announcements`：公告列表（公开，创建时间倒序，keyset 分页）。
pub async fn list_announcements(
    State(state): State<AppState>,
    PathId(id): PathId,
    query: PageQuery,
) -> Result<Json<Vec<Announcement>>, ApiError> {
    communities::ensure_exists(&state.pool, &id).await?;
    let limit = query.limit(Some(20))?.unwrap_or(20);
    let before = match query.cursor_id() {
        Some(cursor) => {
            match communities::announcement_cursor_time(&state.pool, &id, cursor).await? {
                Some(at) => Some((at, cursor.to_owned())),
                None => return Ok(Json(Vec::new())),
            }
        }
        None => None,
    };
    let rows = communities::list_announcements(
        &state.pool,
        &id,
        limit,
        before.as_ref().map(|(at, id)| (*at, id.as_str())),
    )
    .await?;
    Ok(Json(rows.into_iter().map(Announcement::from).collect()))
}

/// `POST /communities/{id}/announcements`：发布公告（owner/admin 或平台 operator）。
pub async fn create_announcement(
    State(state): State<AppState>,
    AuthUser(actor): AuthUser,
    PathId(id): PathId,
    ApiJson(request): ApiJson<CreateAnnouncementRequest>,
) -> Result<(StatusCode, Json<Announcement>), ApiError> {
    ensure_manager(&state, &id, &actor).await?;
    let row = communities::create_announcement(
        &state.pool,
        &id,
        &actor.id,
        &request.title,
        request.body.as_deref(),
        request.pinned.unwrap_or(false),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(row.into())))
}

/// `PATCH /communities/{id}/announcements/{announcementId}`：编辑公告。
pub async fn update_announcement(
    State(state): State<AppState>,
    AuthUser(actor): AuthUser,
    Path((community_id, announcement_id)): Path<(String, String)>,
    ApiJson(request): ApiJson<UpdateAnnouncementRequest>,
) -> Result<Json<Announcement>, ApiError> {
    if !crate::api::is_valid_id(&community_id) || !crate::api::is_valid_id(&announcement_id) {
        return Err(ApiError::Invalid("id 不合法"));
    }
    ensure_manager(&state, &community_id, &actor).await?;
    let row = communities::update_announcement(
        &state.pool,
        &community_id,
        &announcement_id,
        request.title.as_deref(),
        request.body.as_deref(),
        request.pinned,
    )
    .await?;
    Ok(Json(row.into()))
}

/// `DELETE /communities/{id}/announcements/{announcementId}`：删除公告。
pub async fn delete_announcement(
    State(state): State<AppState>,
    AuthUser(actor): AuthUser,
    Path((community_id, announcement_id)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    if !crate::api::is_valid_id(&community_id) || !crate::api::is_valid_id(&announcement_id) {
        return Err(ApiError::Invalid("id 不合法"));
    }
    ensure_manager(&state, &community_id, &actor).await?;
    communities::delete_announcement(&state.pool, &community_id, &announcement_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /communities/{id}/pins`：置顶或精选本社区已发布作品（幂等）。
pub async fn add_pin(
    State(state): State<AppState>,
    AuthUser(actor): AuthUser,
    PathId(id): PathId,
    ApiJson(request): ApiJson<CreatePinRequest>,
) -> Result<Json<CommunityPin>, ApiError> {
    ensure_manager(&state, &id, &actor).await?;
    if !crate::api::is_valid_id(&request.work_id) {
        return Err(ApiError::Invalid("workId 不合法"));
    }
    let kind =
        PinKind::parse(&request.kind).ok_or(ApiError::Invalid("kind 只能是 pin / feature"))?;
    let row = communities::add_pin(&state.pool, &id, &actor.id, &request.work_id, kind).await?;
    Ok(Json(row.into()))
}

/// `DELETE /communities/{id}/pins/{workId}?kind=`：取消置顶或精选。
pub async fn remove_pin(
    State(state): State<AppState>,
    AuthUser(actor): AuthUser,
    Path((community_id, work_id)): Path<(String, String)>,
    RawQuery(raw): RawQuery,
) -> Result<StatusCode, ApiError> {
    if !crate::api::is_valid_id(&community_id) || !crate::api::is_valid_id(&work_id) {
        return Err(ApiError::Invalid("id 不合法"));
    }
    ensure_manager(&state, &community_id, &actor).await?;
    let pairs = parse_query(raw.as_deref());
    let kind = match query_value(&pairs, "kind") {
        Some(Some(value)) if !value.is_empty() => {
            PinKind::parse(&value).ok_or(ApiError::Invalid("kind 只能是 pin / feature"))?
        }
        _ => return Err(ApiError::Invalid("kind 必填，只能是 pin / feature")),
    };
    communities::remove_pin(&state.pool, &community_id, &work_id, kind).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /communities/{id}/stats`：社区统计（公开）。
pub async fn stats(
    State(state): State<AppState>,
    PathId(id): PathId,
) -> Result<Json<CommunityStats>, ApiError> {
    Ok(Json(communities::stats(&state.pool, &id).await?))
}

/// `PUT /communities/{id}/owner`：转让社区 owner（当前 owner 或平台 operator）。
pub async fn transfer_owner(
    State(state): State<AppState>,
    AuthUser(actor): AuthUser,
    PathId(id): PathId,
    ApiJson(request): ApiJson<TransferOwnerRequest>,
) -> Result<Json<CommunityMember>, ApiError> {
    if !crate::api::is_valid_id(&request.user_id) {
        return Err(ApiError::Invalid("userId 不合法"));
    }
    let member = communities::transfer_owner(&state.pool, &id, &actor, &request.user_id).await?;
    Ok(Json(member.into()))
}

/// `DELETE /communities/{id}/members/{userId}`：移除社区成员。
pub async fn remove_member(
    State(state): State<AppState>,
    AuthUser(actor): AuthUser,
    Path((community_id, user_id)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    if !crate::api::is_valid_id(&community_id) || !crate::api::is_valid_id(&user_id) {
        return Err(ApiError::Invalid("id 不合法"));
    }
    communities::remove_member(&state.pool, &community_id, &actor, &user_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /communities/{id}/members/{userId}/mute`：禁言社区成员。
pub async fn mute_member(
    State(state): State<AppState>,
    AuthUser(actor): AuthUser,
    Path((community_id, user_id)): Path<(String, String)>,
    ApiJson(request): ApiJson<MuteMemberRequest>,
) -> Result<Json<CommunitySanction>, ApiError> {
    if !crate::api::is_valid_id(&community_id) || !crate::api::is_valid_id(&user_id) {
        return Err(ApiError::Invalid("id 不合法"));
    }
    let row = communities::mute_member(
        &state.pool,
        &community_id,
        &actor,
        &user_id,
        request.duration_seconds,
        request.reason.as_deref(),
    )
    .await?;
    Ok(Json(row.into()))
}

/// `DELETE /communities/{id}/members/{userId}/mute`：解除禁言。
pub async fn unmute_member(
    State(state): State<AppState>,
    AuthUser(actor): AuthUser,
    Path((community_id, user_id)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    if !crate::api::is_valid_id(&community_id) || !crate::api::is_valid_id(&user_id) {
        return Err(ApiError::Invalid("id 不合法"));
    }
    communities::unmute_member(&state.pool, &community_id, &actor, &user_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /communities/{id}/bans`：封禁社区成员（移出社区并禁止再次加入）。
pub async fn ban_member(
    State(state): State<AppState>,
    AuthUser(actor): AuthUser,
    PathId(id): PathId,
    ApiJson(request): ApiJson<BanMemberRequest>,
) -> Result<Json<CommunitySanction>, ApiError> {
    if !crate::api::is_valid_id(&request.user_id) {
        return Err(ApiError::Invalid("userId 不合法"));
    }
    let row = communities::ban_member(
        &state.pool,
        &id,
        &actor,
        &request.user_id,
        request.reason.as_deref(),
    )
    .await?;
    Ok(Json(row.into()))
}

/// `DELETE /communities/{id}/bans/{userId}`：解除封禁。
pub async fn unban_member(
    State(state): State<AppState>,
    AuthUser(actor): AuthUser,
    Path((community_id, user_id)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    if !crate::api::is_valid_id(&community_id) || !crate::api::is_valid_id(&user_id) {
        return Err(ApiError::Invalid("id 不合法"));
    }
    communities::unban_member(&state.pool, &community_id, &actor, &user_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn view_with_announcement(
    state: &AppState,
    id: &str,
    row: communities::CommunityViewRow,
) -> Result<Json<Community>, ApiError> {
    let mut community: Community = row.into();
    community.latest_announcement = communities::latest_announcement(&state.pool, id)
        .await?
        .map(Into::into);
    Ok(Json(community))
}

/// `POST /communities/{id}/archive`：归档社区（只读）。
pub async fn archive(
    State(state): State<AppState>,
    AuthUser(actor): AuthUser,
    PathId(id): PathId,
) -> Result<Json<Community>, ApiError> {
    let row = communities::set_archived(&state.pool, &id, &actor, true).await?;
    view_with_announcement(&state, &id, row).await
}

/// `POST /communities/{id}/unarchive`：取消归档。
pub async fn unarchive(
    State(state): State<AppState>,
    AuthUser(actor): AuthUser,
    PathId(id): PathId,
) -> Result<Json<Community>, ApiError> {
    let row = communities::set_archived(&state.pool, &id, &actor, false).await?;
    view_with_announcement(&state, &id, row).await
}

/// `GET /communities/{id}/bans?limit=&cursor=`：封禁/禁言列表。
pub async fn list_bans(
    State(state): State<AppState>,
    AuthUser(actor): AuthUser,
    PathId(id): PathId,
    query: PageQuery,
) -> Result<Json<Vec<CommunitySanction>>, ApiError> {
    communities::ensure_bans_viewer(&state.pool, &id, &actor).await?;
    let limit = query
        .limit(Some(communities::MEMBERS_LIMIT))?
        .unwrap_or(communities::MEMBERS_LIMIT);
    let before = match query.cursor_id() {
        Some(cursor) => match communities::sanction_cursor_time(&state.pool, &id, cursor).await? {
            Some(at) => Some((at, cursor.to_owned())),
            None => return Ok(Json(Vec::new())),
        },
        None => None,
    };
    let rows = communities::list_bans(
        &state.pool,
        &id,
        limit,
        before.as_ref().map(|(at, id)| (*at, id.as_str())),
    )
    .await?;
    Ok(Json(
        rows.into_iter().map(CommunitySanction::from).collect(),
    ))
}

/// `GET /discover/communities?limit=`：社区发现/推荐页（公开）。
pub async fn discover_communities(
    State(state): State<AppState>,
    MaybeUser(user): MaybeUser,
    query: PageQuery,
) -> Result<Json<Vec<CommunityRecommendation>>, ApiError> {
    let limit = query.limit(Some(10))?.unwrap_or(10);
    let viewer = user.as_ref().map(|user| user.id.as_str());
    let rows = communities::discover_communities(&state.pool, viewer, limit).await?;
    let items = rows
        .into_iter()
        .map(|row| {
            let my_role = row.my_role;
            CommunityRecommendation {
                community: Community {
                    id: row.id,
                    name: row.name,
                    description: row.description,
                    avatar_color: row.avatar_color,
                    rules: row.rules,
                    status: row.status,
                    member_count: row.member_count,
                    work_count: row.work_count,
                    created_at: row.created_at,
                    joined: my_role.is_some(),
                    my_role,
                    latest_announcement: None,
                },
                score: row.score,
                recent_members_7d: row.recent_members_7d,
                recent_works_7d: row.recent_works_7d,
            }
        })
        .collect();
    Ok(Json(items))
}

/// `GET /communities/{id}/leaderboard/members?limit=`：成员贡献排行（公开）。
pub async fn member_leaderboard(
    State(state): State<AppState>,
    PathId(id): PathId,
    RawQuery(raw): RawQuery,
) -> Result<Json<Vec<CommunityMemberRanking>>, ApiError> {
    let pairs = parse_query(raw.as_deref());
    let window = match query_value(&pairs, "window") {
        Some(Some(value)) if !value.is_empty() => LeaderboardWindow::parse(&value)
            .ok_or(ApiError::Invalid("window 只能是 all / 7d / 30d"))?,
        _ => LeaderboardWindow::All,
    };
    let page = page_from_pairs(&pairs)?;
    communities::ensure_exists(&state.pool, &id).await?;
    let limit = page.limit(Some(20))?.unwrap_or(20);
    let rows = communities::member_leaderboard(&state.pool, &id, window.cutoff(), limit).await?;
    let items = rows
        .into_iter()
        .enumerate()
        .map(|(index, row)| {
            let community_badge = match (row.badge_level, row.badge_name, row.badge_awarded_at) {
                (Some(level), Some(name), Some(awarded_at)) => Some(CommunityBadge {
                    level,
                    name,
                    awarded_at,
                }),
                _ => None,
            };
            let last_active_at = row.user.last_active_at;
            CommunityMemberRanking {
                rank: index as i64 + 1,
                member: CommunityMember {
                    user: row.user.into(),
                    badge_count: row.badge_count,
                    last_active_at,
                    role: row.member_role,
                    joined_at: row.joined_at,
                    community_badge,
                },
                score: row.score,
                xp: row.xp,
                level: row.level,
                work_count: row.work_count,
                likes_received: row.likes_received,
                comment_count: row.member_comment_count,
            }
        })
        .collect();
    Ok(Json(items))
}

/// `GET /communities/{id}/leaderboard/works?limit=`：作品热度排行（公开）。
pub async fn work_leaderboard(
    State(state): State<AppState>,
    PathId(id): PathId,
    RawQuery(raw): RawQuery,
) -> Result<Json<Vec<CommunityWorkRanking>>, ApiError> {
    let pairs = parse_query(raw.as_deref());
    let window = match query_value(&pairs, "window") {
        Some(Some(value)) if !value.is_empty() => LeaderboardWindow::parse(&value)
            .ok_or(ApiError::Invalid("window 只能是 all / 7d / 30d"))?,
        _ => LeaderboardWindow::All,
    };
    let page = page_from_pairs(&pairs)?;
    communities::ensure_exists(&state.pool, &id).await?;
    let limit = page.limit(Some(20))?.unwrap_or(20);
    let rows = crate::works::ranking_works(&state.pool, &id, window.cutoff(), limit).await?;
    let items = rows
        .into_iter()
        .enumerate()
        .map(|(index, row)| CommunityWorkRanking {
            rank: index as i64 + 1,
            work: row.work.into(),
            score: row.score,
            comment_count: row.comment_count,
        })
        .collect();
    Ok(Json(items))
}

fn parse_badge_level(value: &str) -> Result<i64, ApiError> {
    value
        .parse::<i64>()
        .ok()
        .filter(|level| (1..=communities::MAX_BADGE_LEVEL).contains(level))
        .ok_or(ApiError::Invalid("level 需为 1–20 的整数"))
}

/// `GET /communities/{id}/badge-levels`：社区等级徽章配置（公开）。
pub async fn list_badge_levels(
    State(state): State<AppState>,
    PathId(id): PathId,
) -> Result<Json<Vec<CommunityBadgeLevel>>, ApiError> {
    Ok(Json(
        communities::list_badge_levels(&state.pool, &id).await?,
    ))
}

/// `PUT /communities/{id}/badge-levels/{level}`：设置某级自定义徽章名称。
pub async fn set_badge_level(
    State(state): State<AppState>,
    AuthUser(actor): AuthUser,
    Path((community_id, level)): Path<(String, String)>,
    ApiJson(request): ApiJson<UpdateBadgeLevelRequest>,
) -> Result<Json<CommunityBadgeLevel>, ApiError> {
    if !crate::api::is_valid_id(&community_id) {
        return Err(ApiError::Invalid("id 不合法"));
    }
    let level = parse_badge_level(&level)?;
    let row =
        communities::set_badge_level(&state.pool, &community_id, &actor, level, &request.name)
            .await?;
    Ok(Json(row))
}

/// `DELETE /communities/{id}/badge-levels/{level}`：重置某级为默认名称。
pub async fn reset_badge_level(
    State(state): State<AppState>,
    AuthUser(actor): AuthUser,
    Path((community_id, level)): Path<(String, String)>,
) -> Result<Json<CommunityBadgeLevel>, ApiError> {
    if !crate::api::is_valid_id(&community_id) {
        return Err(ApiError::Invalid("id 不合法"));
    }
    let level = parse_badge_level(&level)?;
    let row = communities::reset_badge_level(&state.pool, &community_id, &actor, level).await?;
    Ok(Json(row))
}

/// `PUT /communities/{id}/members/{userId}/badge`：授予/调整成员社区徽章。
pub async fn set_member_badge(
    State(state): State<AppState>,
    AuthUser(actor): AuthUser,
    Path((community_id, user_id)): Path<(String, String)>,
    ApiJson(request): ApiJson<SetMemberBadgeRequest>,
) -> Result<Json<CommunityBadge>, ApiError> {
    if !crate::api::is_valid_id(&community_id) || !crate::api::is_valid_id(&user_id) {
        return Err(ApiError::Invalid("id 不合法"));
    }
    let row =
        communities::set_member_badge(&state.pool, &community_id, &actor, &user_id, request.level)
            .await?;
    Ok(Json(row))
}

/// `DELETE /communities/{id}/members/{userId}/badge`：撤销成员社区徽章。
pub async fn remove_member_badge(
    State(state): State<AppState>,
    AuthUser(actor): AuthUser,
    Path((community_id, user_id)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    if !crate::api::is_valid_id(&community_id) || !crate::api::is_valid_id(&user_id) {
        return Err(ApiError::Invalid("id 不合法"));
    }
    communities::remove_member_badge(&state.pool, &community_id, &actor, &user_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /me/community-badges`：我获得的社区徽章。
pub async fn my_community_badges(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
) -> Result<Json<Vec<MyCommunityBadge>>, ApiError> {
    let rows = communities::my_community_badges(&state.pool, &user.id).await?;
    Ok(Json(rows.into_iter().map(MyCommunityBadge::from).collect()))
}

/// `GET /communities/{id}/members/{userId}/xp`：成员社区贡献经验与等级（公开）。
pub async fn member_xp(
    State(state): State<AppState>,
    Path((community_id, user_id)): Path<(String, String)>,
) -> Result<Json<CommunityMemberXp>, ApiError> {
    if !crate::api::is_valid_id(&community_id) || !crate::api::is_valid_id(&user_id) {
        return Err(ApiError::Invalid("id 不合法"));
    }
    Ok(Json(
        communities::member_xp(&state.pool, &community_id, &user_id).await?,
    ))
}

//! 社区（契约 v5.0）：多社区资料、成员关系与社区角色。

use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool};
use time::{Duration, OffsetDateTime};

use crate::api::dto::{
    Announcement, Community, CommunityBadge, CommunityBadgeLevel, CommunityMember,
    CommunityMemberXp, CommunityMembership, CommunityPin, CommunitySanction, CommunityStats,
    MyCommunity, MyCommunityBadge,
};
use crate::error::ApiError;
use crate::users::{UserRole, UserRow};

pub mod handler;

pub const MEMBERS_LIMIT: i64 = 50;

/// 社区内角色：owner（社长，唯一）> admin > moderator > member。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "community_role", rename_all = "lowercase")]
pub enum CommunityRole {
    Owner,
    Admin,
    Moderator,
    Member,
}

impl CommunityRole {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "owner" => Some(Self::Owner),
            "admin" => Some(Self::Admin),
            "moderator" => Some(Self::Moderator),
            "member" => Some(Self::Member),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Owner => "owner",
            Self::Admin => "admin",
            Self::Moderator => "moderator",
            Self::Member => "member",
        }
    }

    pub fn can_manage_members(self) -> bool {
        matches!(self, Self::Owner | Self::Admin)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "community_status", rename_all = "lowercase")]
pub enum CommunityStatus {
    Active,
    Archived,
}

/// 社区详情行（含成员数/内容数/我的角色）。
#[derive(Debug, Clone, FromRow)]
pub struct CommunityViewRow {
    pub id: String,
    pub name: String,
    pub description: String,
    pub avatar_color: String,
    pub rules: String,
    pub status: CommunityStatus,
    pub created_at: OffsetDateTime,
    pub member_count: i64,
    pub work_count: i64,
    pub my_role: Option<CommunityRole>,
}

impl From<CommunityViewRow> for Community {
    fn from(row: CommunityViewRow) -> Self {
        Self {
            joined: row.my_role.is_some(),
            id: row.id,
            name: row.name,
            description: row.description,
            avatar_color: row.avatar_color,
            rules: row.rules,
            status: row.status,
            member_count: row.member_count,
            work_count: row.work_count,
            created_at: row.created_at,
            my_role: row.my_role,
            latest_announcement: None,
        }
    }
}

/// 成员关系行（/me/communities 与 join 响应）。
#[derive(Debug, Clone, FromRow)]
pub struct MembershipRow {
    pub community_id: String,
    pub role: CommunityRole,
    pub joined_at: OffsetDateTime,
}

impl From<MembershipRow> for CommunityMembership {
    fn from(row: MembershipRow) -> Self {
        Self {
            community_id: row.community_id,
            role: row.role,
            joined_at: row.joined_at,
        }
    }
}

/// 我加入的社区（含社区资料与统计）。
#[derive(Debug, Clone, FromRow)]
pub struct MyCommunityRow {
    pub community_id: String,
    pub name: String,
    pub description: String,
    pub avatar_color: String,
    pub rules: String,
    pub status: CommunityStatus,
    pub created_at: OffsetDateTime,
    pub member_count: i64,
    pub work_count: i64,
    pub role: CommunityRole,
    pub joined_at: OffsetDateTime,
}

impl From<MyCommunityRow> for MyCommunity {
    fn from(row: MyCommunityRow) -> Self {
        let role = row.role;
        Self {
            community: Community {
                id: row.community_id,
                name: row.name,
                description: row.description,
                avatar_color: row.avatar_color,
                rules: row.rules,
                status: row.status,
                member_count: row.member_count,
                work_count: row.work_count,
                created_at: row.created_at,
                joined: true,
                my_role: Some(role),
                latest_announcement: None,
            },
            role,
            joined_at: row.joined_at,
        }
    }
}

/// 社区成员（用户资料 + 社区角色 + 加入时间 + 徽章数）。
#[derive(Debug, Clone, FromRow)]
pub struct MemberRow {
    #[sqlx(flatten)]
    pub user: UserRow,
    pub badge_count: i64,
    pub member_role: CommunityRole,
    pub joined_at: OffsetDateTime,
    pub badge_level: Option<i64>,
    pub badge_name: Option<String>,
    pub badge_awarded_at: Option<OffsetDateTime>,
}

impl From<MemberRow> for CommunityMember {
    fn from(row: MemberRow) -> Self {
        let community_badge = match (row.badge_level, row.badge_name, row.badge_awarded_at) {
            (Some(level), Some(name), Some(awarded_at)) => Some(CommunityBadge {
                level,
                name,
                awarded_at,
            }),
            _ => None,
        };
        Self {
            last_active_at: row.user.last_active_at,
            user: row.user.into(),
            badge_count: row.badge_count,
            role: row.member_role,
            joined_at: row.joined_at,
            community_badge,
        }
    }
}

const MEMBER_SELECT: &str = "SELECT u.id, u.nickname, u.initial, u.avatar_color, u.community_id, \
                                    u.last_active_at, u.comment_count, u.replies_received, \
                                    u.nickname_changed_at, u.role, u.deleted_at, \
                                    (SELECT count(*) FROM grants g WHERE g.user_id = u.id) AS badge_count, \
                                    m.role AS member_role, m.joined_at, \
                                    cb.level::bigint AS badge_level, \
                                    COALESCE(l.name, c.name || 'lv' || cb.level::text) AS badge_name, \
                                    cb.awarded_at AS badge_awarded_at \
                             FROM community_members m \
                             JOIN users u ON u.id = m.user_id \
                             JOIN communities c ON c.id = m.community_id \
                             LEFT JOIN community_member_badges cb \
                               ON cb.community_id = m.community_id AND cb.user_id = m.user_id \
                             LEFT JOIN community_badge_levels l \
                               ON l.community_id = m.community_id AND l.level = cb.level";

/// 社区是否存在。
pub async fn ensure_exists(pool: &PgPool, community_id: &str) -> Result<(), ApiError> {
    let exists: Option<i32> = sqlx::query_scalar("SELECT 1 FROM communities WHERE id = $1")
        .bind(community_id)
        .fetch_optional(pool)
        .await?;
    if exists.is_some() {
        Ok(())
    } else {
        Err(ApiError::NotFound)
    }
}

/// 社区详情；不存在返回 `None`。
pub async fn get_community(
    pool: &PgPool,
    community_id: &str,
    viewer: Option<&str>,
) -> Result<Option<CommunityViewRow>, sqlx::Error> {
    sqlx::query_as::<_, CommunityViewRow>(
        "SELECT c.id, c.name, c.description, c.avatar_color, c.rules, c.status, c.created_at, \
                (SELECT count(*) FROM community_members cm JOIN users u ON u.id = cm.user_id \
                 WHERE cm.community_id = c.id AND u.deleted_at IS NULL) AS member_count, \
                (SELECT count(*) FROM works w \
                 WHERE w.community_id = c.id AND w.status = 'published' AND w.deleted_at IS NULL) AS work_count, \
                (SELECT cm.role FROM community_members cm \
                 WHERE cm.community_id = c.id AND cm.user_id = $2::text) AS my_role \
         FROM communities c WHERE c.id = $1",
    )
    .bind(community_id)
    .bind(viewer)
    .fetch_optional(pool)
    .await
}

/// 我加入的社区：按加入时间倒序。
pub async fn my_communities(
    pool: &PgPool,
    user_id: &str,
) -> Result<Vec<MyCommunityRow>, sqlx::Error> {
    sqlx::query_as::<_, MyCommunityRow>(
        "SELECT m.community_id, c.name, c.description, c.avatar_color, c.rules, c.status, c.created_at, \
                (SELECT count(*) FROM community_members cm JOIN users u ON u.id = cm.user_id \
                 WHERE cm.community_id = c.id AND u.deleted_at IS NULL) AS member_count, \
                (SELECT count(*) FROM works w \
                 WHERE w.community_id = c.id AND w.status = 'published' AND w.deleted_at IS NULL) AS work_count, \
                m.role, m.joined_at \
         FROM community_members m JOIN communities c ON c.id = m.community_id \
         WHERE m.user_id = $1 \
         ORDER BY m.joined_at DESC, c.id DESC",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await
}

/// 加入社区（幂等；已加入则返回现有角色/加入时间）。
pub async fn join(
    pool: &PgPool,
    community_id: &str,
    user_id: &str,
) -> Result<MembershipRow, ApiError> {
    let mut tx = pool.begin().await?;
    let status: Option<CommunityStatus> =
        sqlx::query_scalar("SELECT status FROM communities WHERE id = $1")
            .bind(community_id)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(status) = status else {
        return Err(ApiError::NotFound);
    };
    if status != CommunityStatus::Active {
        return Err(ApiError::CommunityArchived);
    }
    let banned: Option<bool> = sqlx::query_scalar(
        "SELECT banned FROM community_bans WHERE community_id = $1 AND user_id = $2",
    )
    .bind(community_id)
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await?;
    if banned == Some(true) {
        return Err(ApiError::CommunityBanned);
    }
    sqlx::query(
        "INSERT INTO community_members (community_id, user_id, role) VALUES ($1, $2, 'member') \
         ON CONFLICT (community_id, user_id) DO NOTHING",
    )
    .bind(community_id)
    .bind(user_id)
    .execute(&mut *tx)
    .await?;
    let row = sqlx::query_as::<_, MembershipRow>(
        "SELECT community_id, role, joined_at FROM community_members \
         WHERE community_id = $1 AND user_id = $2",
    )
    .bind(community_id)
    .bind(user_id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(row)
}

/// 退出社区：owner 不能直接退出；退出主社区时切换到其他已加入社区，否则 409。
pub async fn leave(pool: &PgPool, community_id: &str, user_id: &str) -> Result<(), ApiError> {
    let mut tx = pool.begin().await?;
    let exists: Option<i32> = sqlx::query_scalar("SELECT 1 FROM communities WHERE id = $1")
        .bind(community_id)
        .fetch_optional(&mut *tx)
        .await?;
    if exists.is_none() {
        return Err(ApiError::NotFound);
    }
    let role: Option<CommunityRole> = sqlx::query_scalar(
        "SELECT role FROM community_members WHERE community_id = $1 AND user_id = $2 FOR UPDATE",
    )
    .bind(community_id)
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(role) = role else {
        return Err(ApiError::NotFound);
    };
    if role == CommunityRole::Owner {
        return Err(ApiError::OwnerCannotLeave);
    }

    let primary: String = sqlx::query_scalar("SELECT community_id FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_one(&mut *tx)
        .await?;

    sqlx::query("DELETE FROM community_members WHERE community_id = $1 AND user_id = $2")
        .bind(community_id)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM community_member_badges WHERE community_id = $1 AND user_id = $2")
        .bind(community_id)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM community_xp_events WHERE community_id = $1 AND user_id = $2")
        .bind(community_id)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM community_member_xp WHERE community_id = $1 AND user_id = $2")
        .bind(community_id)
        .bind(user_id)
        .execute(&mut *tx)
        .await?;

    if primary == community_id {
        let next: Option<String> = sqlx::query_scalar(
            "SELECT community_id FROM community_members WHERE user_id = $1 \
             ORDER BY joined_at ASC, community_id ASC LIMIT 1",
        )
        .bind(user_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(next) = next else {
            return Err(ApiError::HomeCommunityLocked);
        };
        sqlx::query("UPDATE users SET community_id = $2 WHERE id = $1")
            .bind(user_id)
            .bind(&next)
            .execute(&mut *tx)
            .await?;
    }

    tx.commit().await?;
    Ok(())
}

/// 发帖/导入前校验：社区存在且用户是成员。
pub async fn ensure_member(
    pool: &PgPool,
    community_id: &str,
    user_id: &str,
) -> Result<(), ApiError> {
    let member: Option<i32> = sqlx::query_scalar(
        "SELECT 1 FROM community_members WHERE community_id = $1 AND user_id = $2",
    )
    .bind(community_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?;
    if member.is_some() {
        return Ok(());
    }
    ensure_exists(pool, community_id).await?;
    Err(ApiError::NotCommunityMember)
}

/// 成员列表过滤条件。
pub struct MemberFilter<'a> {
    pub role: Option<CommunityRole>,
    pub q: Option<&'a str>,
    pub limit: i64,
    pub before: Option<(OffsetDateTime, &'a str)>,
    pub exclude_user: Option<&'a str>,
}

/// 社区成员列表：按最近活跃倒序（keyset 分页），支持角色筛选、昵称搜索、排除自己。
pub async fn list_members(
    pool: &PgPool,
    community_id: &str,
    filter: MemberFilter<'_>,
) -> Result<Vec<MemberRow>, sqlx::Error> {
    let (before_at, before_id) = match filter.before {
        Some((at, id)) => (Some(at), Some(id)),
        None => (None, None),
    };
    let sql = format!(
        "{MEMBER_SELECT} \
         WHERE m.community_id = $1 AND u.deleted_at IS NULL \
           AND ($2::community_role IS NULL OR m.role = $2) \
           AND ($3::text IS NULL OR position(lower($3) in lower(u.nickname)) > 0) \
           AND ($4::text IS NULL OR u.id <> $4) \
           AND ($5::timestamptz IS NULL OR (u.last_active_at, u.id) < ($5, $6::text)) \
         ORDER BY u.last_active_at DESC, u.id DESC \
         LIMIT $7"
    );
    sqlx::query_as::<_, MemberRow>(&sql)
        .bind(community_id)
        .bind(filter.role)
        .bind(filter.q)
        .bind(filter.exclude_user)
        .bind(before_at)
        .bind(before_id)
        .bind(filter.limit)
        .fetch_all(pool)
        .await
}

/// 成员列表游标解析：成员 id → 最近活跃时间；非成员/已注销返回 `None`。
pub async fn member_cursor_time(
    pool: &PgPool,
    community_id: &str,
    user_id: &str,
) -> Result<Option<OffsetDateTime>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT u.last_active_at FROM community_members m JOIN users u ON u.id = m.user_id \
         WHERE m.community_id = $1 AND m.user_id = $2 AND u.deleted_at IS NULL",
    )
    .bind(community_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await
}

async fn fetch_member(
    conn: &mut sqlx::PgConnection,
    community_id: &str,
    user_id: &str,
) -> Result<Option<MemberRow>, sqlx::Error> {
    let sql = format!(
        "{MEMBER_SELECT} WHERE m.community_id = $1 AND m.user_id = $2 AND u.deleted_at IS NULL"
    );
    sqlx::query_as::<_, MemberRow>(&sql)
        .bind(community_id)
        .bind(user_id)
        .fetch_optional(conn)
        .await
}

/// 设置社区成员角色。
///
/// 规则（契约 v5.0）：
/// - 平台 operator 可管理任意社区（按 owner 级权限处理）；
/// - 否则仅本社区 owner/admin 可管理；
/// - owner 可任免 admin/moderator/member；admin 仅可管理 member/moderator；
/// - 不能修改自己、不能把任何成员设为 owner、不能修改当前 owner 的角色。
pub async fn set_member_role(
    pool: &PgPool,
    community_id: &str,
    actor: &UserRow,
    target_user_id: &str,
    new_role: CommunityRole,
) -> Result<MemberRow, ApiError> {
    if new_role == CommunityRole::Owner {
        return Err(ApiError::Invalid("不能设置 owner 角色"));
    }
    if actor.id == target_user_id {
        return Err(ApiError::Invalid("不能修改自己的社区角色"));
    }

    let mut tx = pool.begin().await?;
    let exists: Option<i32> = sqlx::query_scalar("SELECT 1 FROM communities WHERE id = $1")
        .bind(community_id)
        .fetch_optional(&mut *tx)
        .await?;
    if exists.is_none() {
        return Err(ApiError::NotFound);
    }

    let actor_role: Option<CommunityRole> = sqlx::query_scalar(
        "SELECT role FROM community_members WHERE community_id = $1 AND user_id = $2",
    )
    .bind(community_id)
    .bind(&actor.id)
    .fetch_optional(&mut *tx)
    .await?;
    let effective = if actor.role == UserRole::Operator {
        CommunityRole::Owner
    } else {
        match actor_role {
            Some(role) if role.can_manage_members() => role,
            _ => return Err(ApiError::Forbidden),
        }
    };

    let target_role: Option<CommunityRole> = sqlx::query_scalar(
        "SELECT role FROM community_members WHERE community_id = $1 AND user_id = $2 FOR UPDATE",
    )
    .bind(community_id)
    .bind(target_user_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(target_role) = target_role else {
        return Err(ApiError::NotFound);
    };
    if target_role == CommunityRole::Owner {
        return Err(ApiError::Forbidden);
    }
    if effective == CommunityRole::Admin
        && (target_role == CommunityRole::Admin || new_role == CommunityRole::Admin)
    {
        return Err(ApiError::Forbidden);
    }

    sqlx::query("UPDATE community_members SET role = $3 WHERE community_id = $1 AND user_id = $2")
        .bind(community_id)
        .bind(target_user_id)
        .bind(new_role)
        .execute(&mut *tx)
        .await?;

    let member = fetch_member(&mut tx, community_id, target_user_id)
        .await?
        .ok_or(ApiError::NotFound)?;
    tx.commit().await?;
    Ok(member)
}

pub const MAX_PINS_PER_COMMUNITY: i64 = 3;
pub const MAX_COMMUNITY_DESCRIPTION_CHARS: usize = 200;
pub const MAX_COMMUNITY_RULES_CHARS: usize = 1000;
pub const MAX_ANNOUNCEMENT_TITLE_CHARS: usize = 100;
pub const MAX_ANNOUNCEMENT_BODY_CHARS: usize = 2_000;

/// 置顶 / 精选类型（契约 v5.1）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "pin_kind", rename_all = "lowercase")]
pub enum PinKind {
    Pin,
    Feature,
}

impl PinKind {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "pin" => Some(Self::Pin),
            "feature" => Some(Self::Feature),
            _ => None,
        }
    }
}

/// 创建社区的资料输入。
pub struct CommunityInput<'a> {
    pub name: &'a str,
    pub description: Option<&'a str>,
    pub avatar_color: Option<&'a str>,
    pub rules: Option<&'a str>,
}

/// 编辑社区资料（`None` 表示保持原值）。
pub struct CommunityPatch<'a> {
    pub name: Option<&'a str>,
    pub description: Option<&'a str>,
    pub avatar_color: Option<&'a str>,
    pub rules: Option<&'a str>,
}

fn validate_community_name(value: &str) -> Result<String, ApiError> {
    let value = value.trim();
    let length = value.chars().count();
    if !(2..=20).contains(&length) {
        return Err(ApiError::Invalid("社区名称需 2–20 个字符"));
    }
    if value.chars().any(char::is_control) {
        return Err(ApiError::Invalid("社区名称包含非法字符"));
    }
    Ok(value.to_owned())
}

fn validate_community_color(value: &str) -> Result<String, ApiError> {
    if crate::users::AVATAR_COLORS.contains(&value) {
        Ok(value.to_owned())
    } else {
        Err(ApiError::Invalid("头像颜色不在可选范围内"))
    }
}

fn sanitize_text(value: &str, max: usize, message: &'static str) -> Result<String, ApiError> {
    if value.chars().count() > max {
        return Err(ApiError::Invalid(message));
    }
    let sanitized: String = value
        .chars()
        .map(|character| {
            if character.is_control() && !matches!(character, '\n' | '\r' | '\t') {
                ' '
            } else {
                character
            }
        })
        .collect();
    Ok(sanitized.trim().to_owned())
}

fn is_unique_violation(error: &sqlx::Error) -> bool {
    matches!(error, sqlx::Error::Database(db) if db.is_unique_violation())
}

/// 社区列表：仅 active 社区，创建时间倒序（keyset 分页），支持名称子串搜索。
pub async fn list_communities(
    pool: &PgPool,
    viewer: Option<&str>,
    q: Option<&str>,
    limit: i64,
    before: Option<(OffsetDateTime, &str)>,
) -> Result<Vec<CommunityViewRow>, sqlx::Error> {
    let (before_at, before_id) = match before {
        Some((at, id)) => (Some(at), Some(id)),
        None => (None, None),
    };
    sqlx::query_as::<_, CommunityViewRow>(
        "SELECT c.id, c.name, c.description, c.avatar_color, c.rules, c.status, c.created_at, \
                (SELECT count(*) FROM community_members cm JOIN users u ON u.id = cm.user_id \
                 WHERE cm.community_id = c.id AND u.deleted_at IS NULL) AS member_count, \
                (SELECT count(*) FROM works w \
                 WHERE w.community_id = c.id AND w.status = 'published' AND w.deleted_at IS NULL) AS work_count, \
                (SELECT cm.role FROM community_members cm \
                 WHERE cm.community_id = c.id AND cm.user_id = $1::text) AS my_role \
         FROM communities c \
         WHERE c.status = 'active' \
           AND ($2::text IS NULL OR position(lower($2) in lower(c.name)) > 0) \
           AND ($3::timestamptz IS NULL OR (c.created_at, c.id) < ($3, $4::text)) \
         ORDER BY c.created_at DESC, c.id DESC \
         LIMIT $5",
    )
    .bind(viewer)
    .bind(q)
    .bind(before_at)
    .bind(before_id)
    .bind(limit)
    .fetch_all(pool)
    .await
}

/// 社区列表游标解析：社区 id → 创建时间（仅 active）。
pub async fn community_cursor_time(
    pool: &PgPool,
    community_id: &str,
) -> Result<Option<OffsetDateTime>, sqlx::Error> {
    sqlx::query_scalar("SELECT created_at FROM communities WHERE id = $1 AND status = 'active'")
        .bind(community_id)
        .fetch_optional(pool)
        .await
}

/// 社区管理权限：平台 operator 视为 owner 级；否则需本社区 owner/admin。
/// 返回 `None` 表示无管理权限；社区不存在返回 `NotFound`。
pub async fn manager_role(
    pool: &PgPool,
    community_id: &str,
    actor: &UserRow,
) -> Result<Option<CommunityRole>, ApiError> {
    ensure_exists(pool, community_id).await?;
    if actor.role == UserRole::Operator {
        return Ok(Some(CommunityRole::Owner));
    }
    let role: Option<CommunityRole> = sqlx::query_scalar(
        "SELECT role FROM community_members WHERE community_id = $1 AND user_id = $2",
    )
    .bind(community_id)
    .bind(&actor.id)
    .fetch_optional(pool)
    .await?;
    Ok(role.filter(|role| role.can_manage_members()))
}

/// 以 owner/admin/moderator 身份参与管理的社区列表（举报审核范围，v5.1）。
pub async fn moderated_communities(
    pool: &PgPool,
    user_id: &str,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT community_id FROM community_members \
         WHERE user_id = $1 AND role IN ('owner', 'admin', 'moderator') \
         ORDER BY community_id",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await
}

/// 创建社区：创建者为 owner 并自动加入；校验资料与创建数量上限。
pub async fn create_community(
    pool: &PgPool,
    actor: &UserRow,
    input: CommunityInput<'_>,
    max_owned: u32,
) -> Result<CommunityViewRow, ApiError> {
    let name = validate_community_name(input.name)?;
    let description = match input.description {
        Some(value) => sanitize_text(
            value,
            MAX_COMMUNITY_DESCRIPTION_CHARS,
            "社区简介最多 200 字",
        )?,
        None => String::new(),
    };
    let avatar_color = match input.avatar_color {
        Some(value) => validate_community_color(value)?,
        None => "#FDE68A".to_owned(),
    };
    let rules = match input.rules {
        Some(value) => sanitize_text(value, MAX_COMMUNITY_RULES_CHARS, "社区规则最多 1000 字")?,
        None => String::new(),
    };

    let mut tx = pool.begin().await?;
    let owned: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM community_members WHERE user_id = $1 AND role = 'owner'",
    )
    .bind(&actor.id)
    .fetch_one(&mut *tx)
    .await?;
    if owned >= i64::from(max_owned) {
        return Err(ApiError::CommunityLimitReached);
    }

    let id = format!("c_{}", uuid::Uuid::new_v4().simple());
    let inserted = sqlx::query(
        "INSERT INTO communities (id, name, description, avatar_color, rules) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(&id)
    .bind(&name)
    .bind(&description)
    .bind(&avatar_color)
    .bind(&rules)
    .execute(&mut *tx)
    .await;
    match inserted {
        Ok(_) => {}
        Err(error) if is_unique_violation(&error) => return Err(ApiError::CommunityNameTaken),
        Err(error) => return Err(ApiError::Db(error)),
    }

    sqlx::query(
        "INSERT INTO community_members (community_id, user_id, role) VALUES ($1, $2, 'owner')",
    )
    .bind(&id)
    .bind(&actor.id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    get_community(pool, &id, Some(&actor.id))
        .await?
        .ok_or(ApiError::NotFound)
}

/// 编辑社区资料：owner/admin 或平台 operator；名称唯一冲突 409。
pub async fn update_community(
    pool: &PgPool,
    community_id: &str,
    actor: &UserRow,
    patch: CommunityPatch<'_>,
) -> Result<CommunityViewRow, ApiError> {
    if manager_role(pool, community_id, actor).await?.is_none() {
        return Err(ApiError::Forbidden);
    }
    let name = match patch.name {
        Some(value) => Some(validate_community_name(value)?),
        None => None,
    };
    let description = match patch.description {
        Some(value) => Some(sanitize_text(
            value,
            MAX_COMMUNITY_DESCRIPTION_CHARS,
            "社区简介最多 200 字",
        )?),
        None => None,
    };
    let avatar_color = match patch.avatar_color {
        Some(value) => Some(validate_community_color(value)?),
        None => None,
    };
    let rules = match patch.rules {
        Some(value) => Some(sanitize_text(
            value,
            MAX_COMMUNITY_RULES_CHARS,
            "社区规则最多 1000 字",
        )?),
        None => None,
    };

    let updated = sqlx::query(
        "UPDATE communities \
         SET name = COALESCE($2, name), description = COALESCE($3, description), \
             avatar_color = COALESCE($4, avatar_color), rules = COALESCE($5, rules), \
             updated_at = now() \
         WHERE id = $1",
    )
    .bind(community_id)
    .bind(&name)
    .bind(&description)
    .bind(&avatar_color)
    .bind(&rules)
    .execute(pool)
    .await;
    match updated {
        Ok(_) => {}
        Err(error) if is_unique_violation(&error) => return Err(ApiError::CommunityNameTaken),
        Err(error) => return Err(ApiError::Db(error)),
    }

    get_community(pool, community_id, Some(&actor.id))
        .await?
        .ok_or(ApiError::NotFound)
}

// ---------------- 公告 ----------------

#[derive(Debug, Clone, FromRow)]
pub struct AnnouncementRow {
    pub id: String,
    pub community_id: String,
    pub author_id: String,
    pub title: String,
    pub body: String,
    pub pinned: bool,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

impl From<AnnouncementRow> for Announcement {
    fn from(row: AnnouncementRow) -> Self {
        Self {
            id: row.id,
            community_id: row.community_id,
            author_id: row.author_id,
            title: row.title,
            body: row.body,
            pinned: row.pinned,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }
    }
}

fn validate_announcement_title(value: &str) -> Result<String, ApiError> {
    let value = value.trim();
    let length = value.chars().count();
    if !(1..=MAX_ANNOUNCEMENT_TITLE_CHARS).contains(&length) {
        return Err(ApiError::Invalid("公告标题需 1–100 个字符"));
    }
    if value.chars().any(char::is_control) {
        return Err(ApiError::Invalid("公告标题包含非法字符"));
    }
    Ok(value.to_owned())
}

fn validate_announcement_body(value: &str) -> Result<String, ApiError> {
    let value = value.trim_end();
    if value.chars().count() > MAX_ANNOUNCEMENT_BODY_CHARS {
        return Err(ApiError::Invalid("公告正文最多 2000 字"));
    }
    if value
        .chars()
        .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
    {
        return Err(ApiError::Invalid("公告正文包含非法字符"));
    }
    Ok(value.to_owned())
}

pub async fn latest_announcement(
    pool: &PgPool,
    community_id: &str,
) -> Result<Option<AnnouncementRow>, sqlx::Error> {
    sqlx::query_as::<_, AnnouncementRow>(
        "SELECT * FROM community_announcements WHERE community_id = $1 \
         ORDER BY created_at DESC, id DESC LIMIT 1",
    )
    .bind(community_id)
    .fetch_optional(pool)
    .await
}

pub async fn list_announcements(
    pool: &PgPool,
    community_id: &str,
    limit: i64,
    before: Option<(OffsetDateTime, &str)>,
) -> Result<Vec<AnnouncementRow>, sqlx::Error> {
    let (before_at, before_id) = match before {
        Some((at, id)) => (Some(at), Some(id)),
        None => (None, None),
    };
    sqlx::query_as::<_, AnnouncementRow>(
        "SELECT * FROM community_announcements \
         WHERE community_id = $1 \
           AND ($2::timestamptz IS NULL OR (created_at, id) < ($2, $3::text)) \
         ORDER BY created_at DESC, id DESC LIMIT $4",
    )
    .bind(community_id)
    .bind(before_at)
    .bind(before_id)
    .bind(limit)
    .fetch_all(pool)
    .await
}

pub async fn announcement_cursor_time(
    pool: &PgPool,
    community_id: &str,
    announcement_id: &str,
) -> Result<Option<OffsetDateTime>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT created_at FROM community_announcements WHERE community_id = $1 AND id = $2",
    )
    .bind(community_id)
    .bind(announcement_id)
    .fetch_optional(pool)
    .await
}

pub async fn create_announcement(
    pool: &PgPool,
    community_id: &str,
    author_id: &str,
    title: &str,
    body: Option<&str>,
    pinned: bool,
) -> Result<AnnouncementRow, ApiError> {
    let title = validate_announcement_title(title)?;
    let body = match body {
        Some(value) => validate_announcement_body(value)?,
        None => String::new(),
    };
    let id = format!("ann_{}", uuid::Uuid::new_v4().simple());
    sqlx::query_as::<_, AnnouncementRow>(
        "INSERT INTO community_announcements (id, community_id, author_id, title, body, pinned) \
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING *",
    )
    .bind(&id)
    .bind(community_id)
    .bind(author_id)
    .bind(&title)
    .bind(&body)
    .bind(pinned)
    .fetch_one(pool)
    .await
    .map_err(ApiError::Db)
}

pub async fn update_announcement(
    pool: &PgPool,
    community_id: &str,
    announcement_id: &str,
    title: Option<&str>,
    body: Option<&str>,
    pinned: Option<bool>,
) -> Result<AnnouncementRow, ApiError> {
    let title = match title {
        Some(value) => Some(validate_announcement_title(value)?),
        None => None,
    };
    let body = match body {
        Some(value) => Some(validate_announcement_body(value)?),
        None => None,
    };
    let row = sqlx::query_as::<_, AnnouncementRow>(
        "UPDATE community_announcements \
         SET title = COALESCE($3, title), body = COALESCE($4, body), \
             pinned = COALESCE($5, pinned), updated_at = now() \
         WHERE community_id = $1 AND id = $2 RETURNING *",
    )
    .bind(community_id)
    .bind(announcement_id)
    .bind(&title)
    .bind(&body)
    .bind(pinned)
    .fetch_optional(pool)
    .await?;
    row.ok_or(ApiError::NotFound)
}

pub async fn delete_announcement(
    pool: &PgPool,
    community_id: &str,
    announcement_id: &str,
) -> Result<(), ApiError> {
    let affected =
        sqlx::query("DELETE FROM community_announcements WHERE community_id = $1 AND id = $2")
            .bind(community_id)
            .bind(announcement_id)
            .execute(pool)
            .await?
            .rows_affected();
    if affected == 0 {
        return Err(ApiError::NotFound);
    }
    Ok(())
}

// ---------------- 置顶 / 精选 ----------------

#[derive(Debug, Clone, FromRow)]
pub struct PinRow {
    pub community_id: String,
    pub work_id: String,
    pub kind: PinKind,
    pub pinned_at: OffsetDateTime,
}

impl From<PinRow> for CommunityPin {
    fn from(row: PinRow) -> Self {
        Self {
            community_id: row.community_id,
            work_id: row.work_id,
            kind: row.kind,
            pinned_at: row.pinned_at,
        }
    }
}

pub async fn add_pin(
    pool: &PgPool,
    community_id: &str,
    actor_id: &str,
    work_id: &str,
    kind: PinKind,
) -> Result<PinRow, ApiError> {
    let work = crate::works::find_work(pool, work_id)
        .await?
        .ok_or(ApiError::NotFound)?;
    if work.community_id != community_id || work.status != crate::works::WorkStatus::Published {
        return Err(ApiError::Invalid("只能置顶/精选本社区已发布的作品"));
    }

    let mut tx = pool.begin().await?;
    if kind == PinKind::Pin {
        let existing: Option<i32> = sqlx::query_scalar(
            "SELECT 1 FROM community_pins \
             WHERE community_id = $1 AND work_id = $2 AND kind = 'pin'",
        )
        .bind(community_id)
        .bind(work_id)
        .fetch_optional(&mut *tx)
        .await?;
        if existing.is_none() {
            let count: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM community_pins WHERE community_id = $1 AND kind = 'pin'",
            )
            .bind(community_id)
            .fetch_one(&mut *tx)
            .await?;
            if count >= MAX_PINS_PER_COMMUNITY {
                return Err(ApiError::PinLimitReached);
            }
        }
    }

    sqlx::query(
        "INSERT INTO community_pins (community_id, work_id, kind, pinned_by) \
         VALUES ($1, $2, $3, $4) \
         ON CONFLICT (community_id, work_id, kind) DO NOTHING",
    )
    .bind(community_id)
    .bind(work_id)
    .bind(kind)
    .bind(actor_id)
    .execute(&mut *tx)
    .await?;

    let row = sqlx::query_as::<_, PinRow>(
        "SELECT community_id, work_id, kind, pinned_at FROM community_pins \
         WHERE community_id = $1 AND work_id = $2 AND kind = $3",
    )
    .bind(community_id)
    .bind(work_id)
    .bind(kind)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(row)
}

pub async fn remove_pin(
    pool: &PgPool,
    community_id: &str,
    work_id: &str,
    kind: PinKind,
) -> Result<(), ApiError> {
    let affected = sqlx::query(
        "DELETE FROM community_pins WHERE community_id = $1 AND work_id = $2 AND kind = $3",
    )
    .bind(community_id)
    .bind(work_id)
    .bind(kind)
    .execute(pool)
    .await?
    .rows_affected();
    if affected == 0 {
        return Err(ApiError::NotFound);
    }
    Ok(())
}

pub async fn pin_cursor_time(
    pool: &PgPool,
    community_id: &str,
    work_id: &str,
    kind: PinKind,
) -> Result<Option<OffsetDateTime>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT pinned_at FROM community_pins \
         WHERE community_id = $1 AND work_id = $2 AND kind = $3",
    )
    .bind(community_id)
    .bind(work_id)
    .bind(kind)
    .fetch_optional(pool)
    .await
}

pub const MAX_SANCTION_REASON_CHARS: usize = 200;
pub const MAX_MUTE_SECONDS: i64 = 2_592_000;

/// 处分记录行（封禁 / 禁言）。
#[derive(Debug, Clone, FromRow)]
pub struct SanctionRow {
    pub community_id: String,
    pub user_id: String,
    pub banned: bool,
    pub muted_until: Option<OffsetDateTime>,
    pub reason: String,
    pub created_at: OffsetDateTime,
}

impl From<SanctionRow> for CommunitySanction {
    fn from(row: SanctionRow) -> Self {
        Self {
            community_id: row.community_id,
            user_id: row.user_id,
            banned: row.banned,
            muted_until: row.muted_until,
            reason: row.reason,
            created_at: row.created_at,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
struct StatsRow {
    community_id: String,
    member_count: i64,
    work_count: i64,
    total_views: i64,
    total_unique_views: i64,
    total_saves: i64,
    total_likes: i64,
    comment_count: i64,
    new_members_7d: i64,
    new_works_7d: i64,
}

impl From<StatsRow> for CommunityStats {
    fn from(row: StatsRow) -> Self {
        Self {
            community_id: row.community_id,
            member_count: row.member_count,
            work_count: row.work_count,
            total_views: row.total_views,
            total_unique_views: row.total_unique_views,
            total_saves: row.total_saves,
            total_likes: row.total_likes,
            comment_count: row.comment_count,
            new_members_7d: row.new_members_7d,
            new_works_7d: row.new_works_7d,
        }
    }
}

fn validate_sanction_reason(reason: Option<&str>) -> Result<String, ApiError> {
    let Some(value) = reason else {
        return Ok(String::new());
    };
    sanitize_text(value, MAX_SANCTION_REASON_CHARS, "原因最多 200 字")
}

/// 社区必须存在且未被归档（active）。
pub async fn ensure_active(pool: &PgPool, community_id: &str) -> Result<(), ApiError> {
    let status: Option<CommunityStatus> =
        sqlx::query_scalar("SELECT status FROM communities WHERE id = $1")
            .bind(community_id)
            .fetch_optional(pool)
            .await?;
    let Some(status) = status else {
        return Err(ApiError::NotFound);
    };
    if status != CommunityStatus::Active {
        return Err(ApiError::CommunityArchived);
    }
    Ok(())
}

/// 禁言/封禁限制检查：归档 → `community_archived`；封禁 → `community_banned`；禁言未到期 → `community_muted`。
pub async fn ensure_not_restricted(
    pool: &PgPool,
    community_id: &str,
    user_id: &str,
) -> Result<(), ApiError> {
    ensure_active(pool, community_id).await?;
    let row: Option<(bool, Option<OffsetDateTime>)> = sqlx::query_as(
        "SELECT banned, muted_until FROM community_bans WHERE community_id = $1 AND user_id = $2",
    )
    .bind(community_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?;
    if let Some((banned, muted_until)) = row {
        if banned {
            return Err(ApiError::CommunityBanned);
        }
        if let Some(until) = muted_until
            && until > OffsetDateTime::now_utc()
        {
            return Err(ApiError::CommunityMuted);
        }
    }
    Ok(())
}

/// 发帖/导入校验：社区存在 → 未被封禁/禁言 → 是社区成员。
pub async fn ensure_can_post(
    pool: &PgPool,
    community_id: &str,
    user_id: &str,
) -> Result<(), ApiError> {
    ensure_exists(pool, community_id).await?;
    ensure_not_restricted(pool, community_id, user_id).await?;
    let member: Option<i32> = sqlx::query_scalar(
        "SELECT 1 FROM community_members WHERE community_id = $1 AND user_id = $2",
    )
    .bind(community_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?;
    if member.is_none() {
        return Err(ApiError::NotCommunityMember);
    }
    Ok(())
}

/// 移除成员时同步主社区：若目标主社区是本社区，切到其最早加入的其他社区；无其他社区返回 409。
async fn switch_primary_if_needed(
    tx: &mut sqlx::PgConnection,
    community_id: &str,
    user_id: &str,
) -> Result<(), ApiError> {
    let primary: Option<String> =
        sqlx::query_scalar("SELECT community_id FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_optional(&mut *tx)
            .await?;
    if primary.as_deref() != Some(community_id) {
        return Ok(());
    }
    let next: Option<String> = sqlx::query_scalar(
        "SELECT community_id FROM community_members WHERE user_id = $1 \
         ORDER BY joined_at ASC, community_id ASC LIMIT 1",
    )
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(next) = next else {
        return Err(ApiError::HomeCommunityLocked);
    };
    sqlx::query("UPDATE users SET community_id = $2 WHERE id = $1")
        .bind(user_id)
        .bind(&next)
        .execute(&mut *tx)
        .await?;
    Ok(())
}

/// 移除社区成员（owner/admin 或平台 operator）。
///
/// 规则：不能移除自己、不能移除 owner；admin 不能移除 admin；
/// 若目标是本社区主社区成员则切换其主社区，无其他已加入社区返回 409 `home_community_locked`。
pub async fn remove_member(
    pool: &PgPool,
    community_id: &str,
    actor: &UserRow,
    target_user_id: &str,
) -> Result<(), ApiError> {
    if actor.id == target_user_id {
        return Err(ApiError::Invalid("不能移除自己，请使用退出社区"));
    }
    let mut tx = pool.begin().await?;
    let exists: Option<i32> = sqlx::query_scalar("SELECT 1 FROM communities WHERE id = $1")
        .bind(community_id)
        .fetch_optional(&mut *tx)
        .await?;
    if exists.is_none() {
        return Err(ApiError::NotFound);
    }
    let actor_role = if actor.role == UserRole::Operator {
        Some(CommunityRole::Owner)
    } else {
        let role: Option<CommunityRole> = sqlx::query_scalar(
            "SELECT role FROM community_members WHERE community_id = $1 AND user_id = $2",
        )
        .bind(community_id)
        .bind(&actor.id)
        .fetch_optional(&mut *tx)
        .await?;
        role.filter(|role| role.can_manage_members())
    };
    let Some(actor_role) = actor_role else {
        return Err(ApiError::Forbidden);
    };
    let target_role: Option<CommunityRole> = sqlx::query_scalar(
        "SELECT role FROM community_members WHERE community_id = $1 AND user_id = $2 FOR UPDATE",
    )
    .bind(community_id)
    .bind(target_user_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(target_role) = target_role else {
        return Err(ApiError::NotFound);
    };
    if target_role == CommunityRole::Owner {
        return Err(ApiError::Forbidden);
    }
    if actor_role == CommunityRole::Admin && target_role == CommunityRole::Admin {
        return Err(ApiError::Forbidden);
    }

    sqlx::query("DELETE FROM community_members WHERE community_id = $1 AND user_id = $2")
        .bind(community_id)
        .bind(target_user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM community_member_badges WHERE community_id = $1 AND user_id = $2")
        .bind(community_id)
        .bind(target_user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM community_xp_events WHERE community_id = $1 AND user_id = $2")
        .bind(community_id)
        .bind(target_user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM community_member_xp WHERE community_id = $1 AND user_id = $2")
        .bind(community_id)
        .bind(target_user_id)
        .execute(&mut *tx)
        .await?;
    switch_primary_if_needed(&mut tx, community_id, target_user_id).await?;
    tx.commit().await?;
    Ok(())
}

/// 转让社区 owner：当前 owner 或平台 operator；原 owner 降为 admin，目标成为新 owner。
pub async fn transfer_owner(
    pool: &PgPool,
    community_id: &str,
    actor: &UserRow,
    target_user_id: &str,
) -> Result<MemberRow, ApiError> {
    if actor.id == target_user_id {
        return Err(ApiError::Invalid("不能把 owner 转让给自己"));
    }
    let mut tx = pool.begin().await?;
    let exists: Option<i32> = sqlx::query_scalar("SELECT 1 FROM communities WHERE id = $1")
        .bind(community_id)
        .fetch_optional(&mut *tx)
        .await?;
    if exists.is_none() {
        return Err(ApiError::NotFound);
    }
    let actor_role: Option<CommunityRole> = sqlx::query_scalar(
        "SELECT role FROM community_members WHERE community_id = $1 AND user_id = $2",
    )
    .bind(community_id)
    .bind(&actor.id)
    .fetch_optional(&mut *tx)
    .await?;
    if actor.role != UserRole::Operator && actor_role != Some(CommunityRole::Owner) {
        return Err(ApiError::Forbidden);
    }
    let target_role: Option<CommunityRole> = sqlx::query_scalar(
        "SELECT role FROM community_members WHERE community_id = $1 AND user_id = $2 FOR UPDATE",
    )
    .bind(community_id)
    .bind(target_user_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(target_role) = target_role else {
        return Err(ApiError::NotFound);
    };
    if target_role == CommunityRole::Owner {
        return Err(ApiError::Invalid("目标已是社区 owner"));
    }
    let current_owner: Option<String> = sqlx::query_scalar(
        "SELECT user_id FROM community_members WHERE community_id = $1 AND role = 'owner' FOR UPDATE",
    )
    .bind(community_id)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(owner_id) = current_owner {
        sqlx::query(
            "UPDATE community_members SET role = 'admin' \
             WHERE community_id = $1 AND user_id = $2",
        )
        .bind(community_id)
        .bind(&owner_id)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query(
        "UPDATE community_members SET role = 'owner' WHERE community_id = $1 AND user_id = $2",
    )
    .bind(community_id)
    .bind(target_user_id)
    .execute(&mut *tx)
    .await?;

    let member = fetch_member(&mut tx, community_id, target_user_id)
        .await?
        .ok_or(ApiError::NotFound)?;
    tx.commit().await?;
    Ok(member)
}

/// 禁言社区成员：owner/admin/moderator 或平台 operator；
/// moderator 只能禁言 member；admin 不能禁言 admin/owner；不能禁言 owner/自己/已封禁成员。
pub async fn mute_member(
    pool: &PgPool,
    community_id: &str,
    actor: &UserRow,
    target_user_id: &str,
    duration_seconds: i64,
    reason: Option<&str>,
) -> Result<SanctionRow, ApiError> {
    if !(1..=MAX_MUTE_SECONDS).contains(&duration_seconds) {
        return Err(ApiError::Invalid("durationSeconds 需在 1–2592000 秒之间"));
    }
    let reason = validate_sanction_reason(reason)?;
    if actor.id == target_user_id {
        return Err(ApiError::Invalid("不能禁言自己"));
    }
    let mut tx = pool.begin().await?;
    let exists: Option<i32> = sqlx::query_scalar("SELECT 1 FROM communities WHERE id = $1")
        .bind(community_id)
        .fetch_optional(&mut *tx)
        .await?;
    if exists.is_none() {
        return Err(ApiError::NotFound);
    }
    let actor_role = if actor.role == UserRole::Operator {
        Some(CommunityRole::Owner)
    } else {
        let role: Option<CommunityRole> = sqlx::query_scalar(
            "SELECT role FROM community_members WHERE community_id = $1 AND user_id = $2",
        )
        .bind(community_id)
        .bind(&actor.id)
        .fetch_optional(&mut *tx)
        .await?;
        role.filter(|role| {
            matches!(
                role,
                CommunityRole::Owner | CommunityRole::Admin | CommunityRole::Moderator
            )
        })
    };
    let Some(actor_role) = actor_role else {
        return Err(ApiError::Forbidden);
    };
    let target_role: Option<CommunityRole> = sqlx::query_scalar(
        "SELECT role FROM community_members WHERE community_id = $1 AND user_id = $2 FOR UPDATE",
    )
    .bind(community_id)
    .bind(target_user_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(target_role) = target_role else {
        return Err(ApiError::NotFound);
    };
    if target_role == CommunityRole::Owner {
        return Err(ApiError::Forbidden);
    }
    let allowed = match actor_role {
        CommunityRole::Owner => true,
        CommunityRole::Admin => target_role != CommunityRole::Admin,
        CommunityRole::Moderator => target_role == CommunityRole::Member,
        CommunityRole::Member => false,
    };
    if !allowed {
        return Err(ApiError::Forbidden);
    }
    let existing: Option<bool> = sqlx::query_scalar(
        "SELECT banned FROM community_bans WHERE community_id = $1 AND user_id = $2 FOR UPDATE",
    )
    .bind(community_id)
    .bind(target_user_id)
    .fetch_optional(&mut *tx)
    .await?;
    if existing == Some(true) {
        return Err(ApiError::Invalid("该成员已被封禁"));
    }
    let muted_until = OffsetDateTime::now_utc() + Duration::seconds(duration_seconds);
    let row = sqlx::query_as::<_, SanctionRow>(
        "INSERT INTO community_bans \
            (community_id, user_id, banned, muted_until, reason, banned_by) \
         VALUES ($1, $2, false, $3, $4, $5) \
         ON CONFLICT (community_id, user_id) DO UPDATE \
         SET muted_until = EXCLUDED.muted_until, reason = EXCLUDED.reason, \
             banned_by = EXCLUDED.banned_by, updated_at = now() \
         RETURNING community_id, user_id, banned, muted_until, reason, created_at",
    )
    .bind(community_id)
    .bind(target_user_id)
    .bind(muted_until)
    .bind(&reason)
    .bind(&actor.id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(row)
}

/// 解除禁言（owner/admin/moderator 或平台 operator）；无有效禁言返回 404。
pub async fn unmute_member(
    pool: &PgPool,
    community_id: &str,
    actor: &UserRow,
    target_user_id: &str,
) -> Result<(), ApiError> {
    let mut tx = pool.begin().await?;
    let exists: Option<i32> = sqlx::query_scalar("SELECT 1 FROM communities WHERE id = $1")
        .bind(community_id)
        .fetch_optional(&mut *tx)
        .await?;
    if exists.is_none() {
        return Err(ApiError::NotFound);
    }
    let actor_role = if actor.role == UserRole::Operator {
        Some(CommunityRole::Owner)
    } else {
        let role: Option<CommunityRole> = sqlx::query_scalar(
            "SELECT role FROM community_members WHERE community_id = $1 AND user_id = $2",
        )
        .bind(community_id)
        .bind(&actor.id)
        .fetch_optional(&mut *tx)
        .await?;
        role.filter(|role| {
            matches!(
                role,
                CommunityRole::Owner | CommunityRole::Admin | CommunityRole::Moderator
            )
        })
    };
    if actor_role.is_none() {
        return Err(ApiError::Forbidden);
    }
    let deleted = sqlx::query(
        "DELETE FROM community_bans \
         WHERE community_id = $1 AND user_id = $2 AND banned = false AND muted_until IS NOT NULL",
    )
    .bind(community_id)
    .bind(target_user_id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if deleted == 0 {
        return Err(ApiError::NotFound);
    }
    tx.commit().await?;
    Ok(())
}

/// 封禁社区成员：owner/admin 或平台 operator；移出社区并禁止再次加入。
/// admin 不能封禁 admin/owner；不能封禁 owner/自己；目标须为当前成员；
/// 若目标是其主社区成员则切换主社区，无其他已加入社区返回 409 `home_community_locked`。
pub async fn ban_member(
    pool: &PgPool,
    community_id: &str,
    actor: &UserRow,
    target_user_id: &str,
    reason: Option<&str>,
) -> Result<SanctionRow, ApiError> {
    let reason = validate_sanction_reason(reason)?;
    if actor.id == target_user_id {
        return Err(ApiError::Invalid("不能封禁自己"));
    }
    let mut tx = pool.begin().await?;
    let exists: Option<i32> = sqlx::query_scalar("SELECT 1 FROM communities WHERE id = $1")
        .bind(community_id)
        .fetch_optional(&mut *tx)
        .await?;
    if exists.is_none() {
        return Err(ApiError::NotFound);
    }
    let actor_role = if actor.role == UserRole::Operator {
        Some(CommunityRole::Owner)
    } else {
        let role: Option<CommunityRole> = sqlx::query_scalar(
            "SELECT role FROM community_members WHERE community_id = $1 AND user_id = $2",
        )
        .bind(community_id)
        .bind(&actor.id)
        .fetch_optional(&mut *tx)
        .await?;
        role.filter(|role| role.can_manage_members())
    };
    let Some(actor_role) = actor_role else {
        return Err(ApiError::Forbidden);
    };
    let banned_row: Option<SanctionRow> = sqlx::query_as(
        "SELECT community_id, user_id, banned, muted_until, reason, created_at \
         FROM community_bans WHERE community_id = $1 AND user_id = $2 FOR UPDATE",
    )
    .bind(community_id)
    .bind(target_user_id)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(row) = banned_row
        && row.banned
    {
        return Err(ApiError::Invalid("该成员已被封禁"));
    }
    let target_role: Option<CommunityRole> = sqlx::query_scalar(
        "SELECT role FROM community_members WHERE community_id = $1 AND user_id = $2 FOR UPDATE",
    )
    .bind(community_id)
    .bind(target_user_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(target_role) = target_role else {
        return Err(ApiError::NotFound);
    };
    if target_role == CommunityRole::Owner {
        return Err(ApiError::Forbidden);
    }
    if actor_role == CommunityRole::Admin && target_role == CommunityRole::Admin {
        return Err(ApiError::Forbidden);
    }

    sqlx::query("DELETE FROM community_members WHERE community_id = $1 AND user_id = $2")
        .bind(community_id)
        .bind(target_user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM community_member_badges WHERE community_id = $1 AND user_id = $2")
        .bind(community_id)
        .bind(target_user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM community_xp_events WHERE community_id = $1 AND user_id = $2")
        .bind(community_id)
        .bind(target_user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM community_member_xp WHERE community_id = $1 AND user_id = $2")
        .bind(community_id)
        .bind(target_user_id)
        .execute(&mut *tx)
        .await?;
    switch_primary_if_needed(&mut tx, community_id, target_user_id).await?;

    let row = sqlx::query_as::<_, SanctionRow>(
        "INSERT INTO community_bans \
            (community_id, user_id, banned, muted_until, reason, banned_by) \
         VALUES ($1, $2, true, NULL, $3, $4) \
         ON CONFLICT (community_id, user_id) DO UPDATE \
         SET banned = true, muted_until = NULL, reason = EXCLUDED.reason, \
             banned_by = EXCLUDED.banned_by, updated_at = now() \
         RETURNING community_id, user_id, banned, muted_until, reason, created_at",
    )
    .bind(community_id)
    .bind(target_user_id)
    .bind(&reason)
    .bind(&actor.id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(row)
}

/// 解除封禁（owner/admin 或平台 operator）；无有效封禁返回 404。
pub async fn unban_member(
    pool: &PgPool,
    community_id: &str,
    actor: &UserRow,
    target_user_id: &str,
) -> Result<(), ApiError> {
    let mut tx = pool.begin().await?;
    let exists: Option<i32> = sqlx::query_scalar("SELECT 1 FROM communities WHERE id = $1")
        .bind(community_id)
        .fetch_optional(&mut *tx)
        .await?;
    if exists.is_none() {
        return Err(ApiError::NotFound);
    }
    let actor_role = if actor.role == UserRole::Operator {
        Some(CommunityRole::Owner)
    } else {
        let role: Option<CommunityRole> = sqlx::query_scalar(
            "SELECT role FROM community_members WHERE community_id = $1 AND user_id = $2",
        )
        .bind(community_id)
        .bind(&actor.id)
        .fetch_optional(&mut *tx)
        .await?;
        role.filter(|role| role.can_manage_members())
    };
    if actor_role.is_none() {
        return Err(ApiError::Forbidden);
    }
    let row: Option<(bool, Option<OffsetDateTime>)> = sqlx::query_as(
        "SELECT banned, muted_until FROM community_bans \
         WHERE community_id = $1 AND user_id = $2 FOR UPDATE",
    )
    .bind(community_id)
    .bind(target_user_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((banned, muted_until)) = row else {
        return Err(ApiError::NotFound);
    };
    if !banned {
        return Err(ApiError::NotFound);
    }
    if muted_until.is_some() {
        sqlx::query(
            "UPDATE community_bans SET banned = false, updated_at = now() \
             WHERE community_id = $1 AND user_id = $2",
        )
        .bind(community_id)
        .bind(target_user_id)
        .execute(&mut *tx)
        .await?;
    } else {
        sqlx::query("DELETE FROM community_bans WHERE community_id = $1 AND user_id = $2")
            .bind(community_id)
            .bind(target_user_id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// 社区统计（成员数、已发布作品数、阅读/收藏/点赞汇总、评论数、7 日新增）。
pub async fn stats(pool: &PgPool, community_id: &str) -> Result<CommunityStats, ApiError> {
    ensure_exists(pool, community_id).await?;
    let row = sqlx::query_as::<_, StatsRow>(
        "SELECT c.id AS community_id, \
                (SELECT count(*) FROM community_members cm JOIN users u ON u.id = cm.user_id \
                 WHERE cm.community_id = c.id AND u.deleted_at IS NULL)::bigint AS member_count, \
                (SELECT count(*) FROM works w \
                 WHERE w.community_id = c.id AND w.status = 'published' AND w.deleted_at IS NULL)::bigint AS work_count, \
                COALESCE((SELECT sum(s.views) FROM works w JOIN article_stats s ON s.article_id = w.id \
                 WHERE w.community_id = c.id AND w.status = 'published' AND w.deleted_at IS NULL), 0)::bigint AS total_views, \
                COALESCE((SELECT sum(s.unique_views) FROM works w JOIN article_stats s ON s.article_id = w.id \
                 WHERE w.community_id = c.id AND w.status = 'published' AND w.deleted_at IS NULL), 0)::bigint AS total_unique_views, \
                COALESCE((SELECT sum(s.saved_by) FROM works w JOIN article_stats s ON s.article_id = w.id \
                 WHERE w.community_id = c.id AND w.status = 'published' AND w.deleted_at IS NULL), 0)::bigint AS total_saves, \
                COALESCE((SELECT sum(s.likes) FROM works w JOIN article_stats s ON s.article_id = w.id \
                 WHERE w.community_id = c.id AND w.status = 'published' AND w.deleted_at IS NULL), 0)::bigint AS total_likes, \
                (SELECT count(*) FROM comments cmt JOIN works w ON w.id = cmt.work_id \
                 WHERE w.community_id = c.id AND w.status = 'published' AND w.deleted_at IS NULL)::bigint AS comment_count, \
                (SELECT count(*) FROM community_members cm JOIN users u ON u.id = cm.user_id \
                 WHERE cm.community_id = c.id AND u.deleted_at IS NULL \
                   AND cm.joined_at >= now() - interval '7 days')::bigint AS new_members_7d, \
                (SELECT count(*) FROM works w \
                 WHERE w.community_id = c.id AND w.status = 'published' AND w.deleted_at IS NULL \
                   AND w.published_at >= now() - interval '7 days')::bigint AS new_works_7d \
         FROM communities c WHERE c.id = $1",
    )
    .bind(community_id)
    .fetch_one(pool)
    .await?;
    Ok(row.into())
}

/// 归档 / 取消归档社区（owner/admin 或平台 operator）。
pub async fn set_archived(
    pool: &PgPool,
    community_id: &str,
    actor: &UserRow,
    archived: bool,
) -> Result<CommunityViewRow, ApiError> {
    if manager_role(pool, community_id, actor).await?.is_none() {
        return Err(ApiError::Forbidden);
    }
    let status = if archived {
        CommunityStatus::Archived
    } else {
        CommunityStatus::Active
    };
    sqlx::query("UPDATE communities SET status = $2, updated_at = now() WHERE id = $1")
        .bind(community_id)
        .bind(status)
        .execute(pool)
        .await?;
    get_community(pool, community_id, Some(&actor.id))
        .await?
        .ok_or(ApiError::NotFound)
}

/// 处分列表可视权限：平台 operator 或社区 owner/admin/moderator。
pub async fn ensure_bans_viewer(
    pool: &PgPool,
    community_id: &str,
    actor: &UserRow,
) -> Result<(), ApiError> {
    ensure_exists(pool, community_id).await?;
    if actor.role == UserRole::Operator {
        return Ok(());
    }
    let role: Option<CommunityRole> = sqlx::query_scalar(
        "SELECT role FROM community_members WHERE community_id = $1 AND user_id = $2",
    )
    .bind(community_id)
    .bind(&actor.id)
    .fetch_optional(pool)
    .await?;
    if matches!(
        role,
        Some(CommunityRole::Owner | CommunityRole::Admin | CommunityRole::Moderator)
    ) {
        Ok(())
    } else {
        Err(ApiError::Forbidden)
    }
}

/// 封禁/禁言列表：按创建时间倒序（keyset 分页）。
pub async fn list_bans(
    pool: &PgPool,
    community_id: &str,
    limit: i64,
    before: Option<(OffsetDateTime, &str)>,
) -> Result<Vec<SanctionRow>, sqlx::Error> {
    let (before_at, before_id) = match before {
        Some((at, id)) => (Some(at), Some(id)),
        None => (None, None),
    };
    sqlx::query_as::<_, SanctionRow>(
        "SELECT community_id, user_id, banned, muted_until, reason, created_at \
         FROM community_bans \
         WHERE community_id = $1 \
           AND ($2::timestamptz IS NULL OR (created_at, user_id) < ($2, $3::text)) \
         ORDER BY created_at DESC, user_id DESC \
         LIMIT $4",
    )
    .bind(community_id)
    .bind(before_at)
    .bind(before_id)
    .bind(limit)
    .fetch_all(pool)
    .await
}

/// 处分列表游标：user_id → created_at。
pub async fn sanction_cursor_time(
    pool: &PgPool,
    community_id: &str,
    user_id: &str,
) -> Result<Option<OffsetDateTime>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT created_at FROM community_bans WHERE community_id = $1 AND user_id = $2",
    )
    .bind(community_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await
}

/// 社区发现页行：社区 + 推荐热度分。
#[derive(Debug, Clone, FromRow)]
pub struct DiscoveryRow {
    pub id: String,
    pub name: String,
    pub description: String,
    pub avatar_color: String,
    pub rules: String,
    pub status: CommunityStatus,
    pub created_at: OffsetDateTime,
    pub member_count: i64,
    pub work_count: i64,
    pub my_role: Option<CommunityRole>,
    pub recent_members_7d: i64,
    pub recent_works_7d: i64,
    pub score: i64,
}

/// 社区发现/推荐：仅 active 社区，按热度分排序。
/// `score = member_count*2 + work_count*3 + recent_members_7d*5 + recent_works_7d*4`。
pub async fn discover_communities(
    pool: &PgPool,
    viewer: Option<&str>,
    limit: i64,
) -> Result<Vec<DiscoveryRow>, sqlx::Error> {
    sqlx::query_as::<_, DiscoveryRow>(
        "WITH stats AS ( \
             SELECT c.id, c.name, c.description, c.avatar_color, c.rules, c.status, c.created_at, \
                    (SELECT count(*) FROM community_members cm JOIN users u ON u.id = cm.user_id \
                     WHERE cm.community_id = c.id AND u.deleted_at IS NULL) AS member_count, \
                    (SELECT count(*) FROM works w \
                     WHERE w.community_id = c.id AND w.status = 'published' AND w.deleted_at IS NULL) AS work_count, \
                    (SELECT count(*) FROM community_members cm JOIN users u ON u.id = cm.user_id \
                     WHERE cm.community_id = c.id AND u.deleted_at IS NULL \
                       AND cm.joined_at >= now() - interval '7 days') AS recent_members_7d, \
                    (SELECT count(*) FROM works w \
                     WHERE w.community_id = c.id AND w.status = 'published' AND w.deleted_at IS NULL \
                       AND w.published_at >= now() - interval '7 days') AS recent_works_7d \
             FROM communities c WHERE c.status = 'active' \
         ) \
         SELECT s.id, s.name, s.description, s.avatar_color, s.rules, s.status, s.created_at, \
                s.member_count, s.work_count, \
                (SELECT cm.role FROM community_members cm \
                 WHERE cm.community_id = s.id AND cm.user_id = $1::text) AS my_role, \
                s.recent_members_7d, s.recent_works_7d, \
                (s.member_count * 2 + s.work_count * 3 \
                 + s.recent_members_7d * 5 + s.recent_works_7d * 4)::bigint AS score \
         FROM stats s \
         ORDER BY score DESC, s.id ASC \
         LIMIT $2",
    )
    .bind(viewer)
    .bind(limit)
    .fetch_all(pool)
    .await
}

/// 排行榜时间窗口（契约 v5.5）：all / 7d / 30d。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeaderboardWindow {
    All,
    Days(i32),
}

impl LeaderboardWindow {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "all" => Some(Self::All),
            "7d" => Some(Self::Days(7)),
            "30d" => Some(Self::Days(30)),
            _ => None,
        }
    }

    /// 窗口起点（None = 不限制）：按服务端当前 UTC 时间向前 N 天。
    pub fn cutoff(self) -> Option<OffsetDateTime> {
        match self {
            Self::All => None,
            Self::Days(days) => Some(OffsetDateTime::now_utc() - Duration::days(i64::from(days))),
        }
    }
}

/// 成员贡献排行行。
#[derive(Debug, Clone, FromRow)]
pub struct MemberRankingRow {
    #[sqlx(flatten)]
    pub user: UserRow,
    pub badge_count: i64,
    pub member_role: CommunityRole,
    pub joined_at: OffsetDateTime,
    pub badge_level: Option<i64>,
    pub badge_name: Option<String>,
    pub badge_awarded_at: Option<OffsetDateTime>,
    pub xp: i64,
    pub level: i64,
    pub work_count: i64,
    pub likes_received: i64,
    pub member_comment_count: i64,
    pub score: i64,
}

/// 社区成员贡献排行：仅未注销成员；
/// `score = work_count*10 + likes_received + comment_count`；
/// 同分按作品数倒序、用户 id 升序。
pub async fn member_leaderboard(
    pool: &PgPool,
    community_id: &str,
    cutoff: Option<OffsetDateTime>,
    limit: i64,
) -> Result<Vec<MemberRankingRow>, sqlx::Error> {
    sqlx::query_as::<_, MemberRankingRow>(
        "WITH member_stats AS ( \
             SELECT m.community_id, m.user_id, \
                    (SELECT count(*) FROM works w \
                     WHERE w.author_id = m.user_id AND w.community_id = m.community_id \
                       AND w.status = 'published' AND w.deleted_at IS NULL \
                       AND ($3::timestamptz IS NULL OR w.published_at >= $3)) AS work_count, \
                    COALESCE((SELECT sum(s.likes) FROM works w \
                              JOIN article_stats s ON s.article_id = w.id \
                              WHERE w.author_id = m.user_id AND w.community_id = m.community_id \
                                AND w.status = 'published' AND w.deleted_at IS NULL \
                                AND ($3::timestamptz IS NULL OR w.published_at >= $3)), 0)::bigint AS likes_received, \
                    (SELECT count(*) FROM comments c JOIN works w ON w.id = c.work_id \
                     WHERE c.author_id = m.user_id AND w.community_id = m.community_id \
                       AND w.status = 'published' AND w.deleted_at IS NULL \
                       AND ($3::timestamptz IS NULL OR c.created_at >= $3)) AS comment_count \
             FROM community_members m \
             WHERE m.community_id = $1 \
         ) \
         SELECT u.id, u.nickname, u.initial, u.avatar_color, u.community_id, \
                u.last_active_at, u.comment_count, u.replies_received, \
                u.nickname_changed_at, u.role, u.deleted_at, \
                (SELECT count(*) FROM grants g WHERE g.user_id = u.id) AS badge_count, \
                m.role AS member_role, m.joined_at, \
                cb.level::bigint AS badge_level, \
                COALESCE(l.name, c.name || 'lv' || cb.level::text) AS badge_name, \
                cb.awarded_at AS badge_awarded_at, \
                COALESCE(x.xp, 0)::bigint AS xp, \
                COALESCE(x.level, 1)::bigint AS level, \
                ms.work_count::bigint AS work_count, \
                ms.likes_received, \
                ms.comment_count::bigint AS member_comment_count, \
                (ms.work_count * 10 + ms.likes_received + ms.comment_count)::bigint AS score \
         FROM member_stats ms \
         JOIN community_members m ON m.community_id = ms.community_id AND m.user_id = ms.user_id \
         JOIN users u ON u.id = ms.user_id \
         JOIN communities c ON c.id = ms.community_id \
         LEFT JOIN community_member_badges cb \
           ON cb.community_id = ms.community_id AND cb.user_id = ms.user_id \
         LEFT JOIN community_badge_levels l \
           ON l.community_id = ms.community_id AND l.level = cb.level \
         LEFT JOIN community_member_xp x \
           ON x.community_id = ms.community_id AND x.user_id = ms.user_id \
         WHERE u.deleted_at IS NULL \
         ORDER BY score DESC, work_count DESC, u.id ASC \
         LIMIT $2",
    )
    .bind(community_id)
    .bind(limit)
    .bind(cutoff)
    .fetch_all(pool)
    .await
}

pub const MAX_BADGE_LEVEL: i64 = 20;
pub const MAX_BADGE_NAME_CHARS: usize = 30;

/// 默认等级徽章名称：社区名称 + lv + 等级（如 `Feel 社区lv1`）。
pub fn default_badge_name(community_name: &str, level: i64) -> String {
    format!("{community_name}lv{level}")
}

#[derive(Debug, Clone, FromRow)]
struct BadgeLevelOverrideRow {
    level: i64,
    name: String,
}

#[derive(Debug, Clone, FromRow)]
struct MemberBadgeRow {
    level: i64,
    name: String,
    awarded_at: OffsetDateTime,
}

impl From<MemberBadgeRow> for CommunityBadge {
    fn from(row: MemberBadgeRow) -> Self {
        Self {
            level: row.level,
            name: row.name,
            awarded_at: row.awarded_at,
        }
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct MyCommunityBadgeRow {
    pub community_id: String,
    pub community_name: String,
    pub level: i64,
    pub name: String,
    pub awarded_at: OffsetDateTime,
}

impl From<MyCommunityBadgeRow> for MyCommunityBadge {
    fn from(row: MyCommunityBadgeRow) -> Self {
        Self {
            community_id: row.community_id,
            community_name: row.community_name,
            level: row.level,
            name: row.name,
            awarded_at: row.awarded_at,
        }
    }
}

fn validate_badge_level_value(level: i64) -> Result<i64, ApiError> {
    if (1..=MAX_BADGE_LEVEL).contains(&level) {
        Ok(level)
    } else {
        Err(ApiError::Invalid("level 需为 1–20 的整数"))
    }
}

fn validate_badge_name(value: &str) -> Result<String, ApiError> {
    let value = value.trim();
    let length = value.chars().count();
    if !(1..=MAX_BADGE_NAME_CHARS).contains(&length) {
        return Err(ApiError::Invalid("徽章名称需 1–30 个字符"));
    }
    if value.chars().any(char::is_control) {
        return Err(ApiError::Invalid("徽章名称包含非法字符"));
    }
    Ok(value.to_owned())
}

/// 社区等级徽章配置：固定 1–20 级（D&D 等级体系）；未自定义时默认 `社区名称+lv+等级`。
pub async fn list_badge_levels(
    pool: &PgPool,
    community_id: &str,
) -> Result<Vec<CommunityBadgeLevel>, ApiError> {
    let community_name: Option<String> =
        sqlx::query_scalar("SELECT name FROM communities WHERE id = $1")
            .bind(community_id)
            .fetch_optional(pool)
            .await?;
    let Some(community_name) = community_name else {
        return Err(ApiError::NotFound);
    };
    let overrides: std::collections::HashMap<i64, String> = sqlx::query_as::<
        _,
        BadgeLevelOverrideRow,
    >(
        "SELECT level::bigint AS level, name FROM community_badge_levels WHERE community_id = $1",
    )
    .bind(community_id)
    .fetch_all(pool)
    .await?
    .into_iter()
    .map(|row| (row.level, row.name))
    .collect();

    Ok((1..=MAX_BADGE_LEVEL)
        .map(|level| match overrides.get(&level) {
            Some(custom) => CommunityBadgeLevel {
                level,
                name: custom.clone(),
                custom: true,
            },
            None => CommunityBadgeLevel {
                level,
                name: default_badge_name(&community_name, level),
                custom: false,
            },
        })
        .collect())
}

/// 设置某一级的自定义徽章名称（owner/admin 或平台 operator）。
pub async fn set_badge_level(
    pool: &PgPool,
    community_id: &str,
    actor: &UserRow,
    level: i64,
    name: &str,
) -> Result<CommunityBadgeLevel, ApiError> {
    let level = validate_badge_level_value(level)?;
    let name = validate_badge_name(name)?;
    if manager_role(pool, community_id, actor).await?.is_none() {
        return Err(ApiError::Forbidden);
    }
    sqlx::query(
        "INSERT INTO community_badge_levels (community_id, level, name, updated_by, updated_at) \
         VALUES ($1, $2, $3, $4, now()) \
         ON CONFLICT (community_id, level) DO UPDATE \
         SET name = EXCLUDED.name, updated_by = EXCLUDED.updated_by, updated_at = now()",
    )
    .bind(community_id)
    .bind(level as i16)
    .bind(&name)
    .bind(&actor.id)
    .execute(pool)
    .await?;
    Ok(CommunityBadgeLevel {
        level,
        name,
        custom: true,
    })
}

/// 重置某一级为默认名称（社区名称+lv+等级）；幂等。
pub async fn reset_badge_level(
    pool: &PgPool,
    community_id: &str,
    actor: &UserRow,
    level: i64,
) -> Result<CommunityBadgeLevel, ApiError> {
    let level = validate_badge_level_value(level)?;
    if manager_role(pool, community_id, actor).await?.is_none() {
        return Err(ApiError::Forbidden);
    }
    let community_name: String = sqlx::query_scalar("SELECT name FROM communities WHERE id = $1")
        .bind(community_id)
        .fetch_one(pool)
        .await?;
    sqlx::query("DELETE FROM community_badge_levels WHERE community_id = $1 AND level = $2")
        .bind(community_id)
        .bind(level as i16)
        .execute(pool)
        .await?;
    Ok(CommunityBadgeLevel {
        level,
        name: default_badge_name(&community_name, level),
        custom: false,
    })
}

async fn ensure_badge_awarder(
    pool: &PgPool,
    community_id: &str,
    actor: &UserRow,
) -> Result<(), ApiError> {
    ensure_exists(pool, community_id).await?;
    if actor.role == UserRole::Operator {
        return Ok(());
    }
    let role: Option<CommunityRole> = sqlx::query_scalar(
        "SELECT role FROM community_members WHERE community_id = $1 AND user_id = $2",
    )
    .bind(community_id)
    .bind(&actor.id)
    .fetch_optional(pool)
    .await?;
    if matches!(
        role,
        Some(CommunityRole::Owner | CommunityRole::Admin | CommunityRole::Moderator)
    ) {
        Ok(())
    } else {
        Err(ApiError::Forbidden)
    }
}

async fn fetch_member_badge(
    pool: &PgPool,
    community_id: &str,
    user_id: &str,
) -> Result<Option<MemberBadgeRow>, sqlx::Error> {
    sqlx::query_as::<_, MemberBadgeRow>(
        "SELECT b.level::bigint AS level, \
                COALESCE(l.name, c.name || 'lv' || b.level::text) AS name, \
                b.awarded_at \
         FROM community_member_badges b \
         JOIN communities c ON c.id = b.community_id \
         LEFT JOIN community_badge_levels l \
           ON l.community_id = b.community_id AND l.level = b.level \
         WHERE b.community_id = $1 AND b.user_id = $2",
    )
    .bind(community_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await
}

/// 授予/调整成员的社区等级徽章（owner/admin/moderator 或平台 operator；目标须为当前成员）。
pub async fn set_member_badge(
    pool: &PgPool,
    community_id: &str,
    actor: &UserRow,
    target_user_id: &str,
    level: i64,
) -> Result<CommunityBadge, ApiError> {
    let level = validate_badge_level_value(level)?;
    ensure_badge_awarder(pool, community_id, actor).await?;
    let member: Option<i32> = sqlx::query_scalar(
        "SELECT 1 FROM community_members WHERE community_id = $1 AND user_id = $2",
    )
    .bind(community_id)
    .bind(target_user_id)
    .fetch_optional(pool)
    .await?;
    if member.is_none() {
        return Err(ApiError::NotFound);
    }
    sqlx::query(
        "INSERT INTO community_member_badges (community_id, user_id, level, awarded_by, awarded_at) \
         VALUES ($1, $2, $3, $4, now()) \
         ON CONFLICT (community_id, user_id) DO UPDATE \
         SET level = EXCLUDED.level, awarded_by = EXCLUDED.awarded_by, awarded_at = now()",
    )
    .bind(community_id)
    .bind(target_user_id)
    .bind(level as i16)
    .bind(&actor.id)
    .execute(pool)
    .await?;
    let row = fetch_member_badge(pool, community_id, target_user_id)
        .await?
        .ok_or(ApiError::NotFound)?;
    Ok(row.into())
}

/// 撤销成员的社区等级徽章；没有徽章返回 404。
pub async fn remove_member_badge(
    pool: &PgPool,
    community_id: &str,
    actor: &UserRow,
    target_user_id: &str,
) -> Result<(), ApiError> {
    ensure_badge_awarder(pool, community_id, actor).await?;
    let affected =
        sqlx::query("DELETE FROM community_member_badges WHERE community_id = $1 AND user_id = $2")
            .bind(community_id)
            .bind(target_user_id)
            .execute(pool)
            .await?
            .rows_affected();
    if affected == 0 {
        return Err(ApiError::NotFound);
    }
    Ok(())
}

/// 我获得的社区徽章：按授予时间倒序。
pub async fn my_community_badges(
    pool: &PgPool,
    user_id: &str,
) -> Result<Vec<MyCommunityBadgeRow>, sqlx::Error> {
    sqlx::query_as::<_, MyCommunityBadgeRow>(
        "SELECT b.community_id, c.name AS community_name, \
                b.level::bigint AS level, \
                COALESCE(l.name, c.name || 'lv' || b.level::text) AS name, \
                b.awarded_at \
         FROM community_member_badges b \
         JOIN communities c ON c.id = b.community_id \
         LEFT JOIN community_badge_levels l \
           ON l.community_id = b.community_id AND l.level = b.level \
         WHERE b.user_id = $1 \
         ORDER BY b.awarded_at DESC, b.community_id DESC",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await
}

// ---------------- 社区贡献经验与自动升级（契约 v5.7） ----------------

pub const XP_WORK: i64 = 20;
pub const XP_LIKE: i64 = 5;
pub const XP_COMMENT: i64 = 5;
pub const XP_ACTIVE_DAILY: i64 = 10;

/// D&D 5e 风格 1–20 级累计经验阈值（Lv1 = 0 ... Lv20 = 355000）。
pub const XP_LEVEL_THRESHOLDS: [i64; 20] = [
    0, 300, 900, 2_700, 6_500, 14_000, 23_000, 34_000, 48_000, 64_000, 85_000, 100_000, 120_000,
    140_000, 165_000, 195_000, 225_000, 265_000, 305_000, 355_000,
];

/// 按累计经验计算等级（1–20）。
pub fn level_for_xp(xp: i64) -> i64 {
    let mut level = 1;
    for (index, threshold) in XP_LEVEL_THRESHOLDS.iter().enumerate() {
        if xp >= *threshold {
            level = index as i64 + 1;
        } else {
            break;
        }
    }
    level
}

/// 升到下一级所需的累计经验；已满 20 级返回 `None`。
pub fn next_level_threshold(level: i64) -> Option<i64> {
    if level >= MAX_BADGE_LEVEL {
        None
    } else {
        XP_LEVEL_THRESHOLDS.get(level as usize).copied()
    }
}

async fn is_community_member(
    conn: &mut sqlx::PgConnection,
    community_id: &str,
    user_id: &str,
) -> Result<bool, sqlx::Error> {
    let row: Option<i32> = sqlx::query_scalar(
        "SELECT 1 FROM community_members WHERE community_id = $1 AND user_id = $2",
    )
    .bind(community_id)
    .bind(user_id)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(row.is_some())
}

fn utc_today_string() -> String {
    OffsetDateTime::now_utc().date().to_string()
}

/// 记录一次经验事件并累加经验/等级；流水按 `(community, user, kind, ref)` 幂等去重。
/// 仅当前社区成员可获得经验；首次获得经验或新等级高于当前徽章等级时自动发放/更新徽章。
async fn award_xp(
    conn: &mut sqlx::PgConnection,
    community_id: &str,
    user_id: &str,
    kind: &str,
    ref_id: &str,
    amount: i64,
) -> Result<(), sqlx::Error> {
    if !is_community_member(&mut *conn, community_id, user_id).await? {
        return Ok(());
    }
    let inserted = sqlx::query(
        "INSERT INTO community_xp_events (community_id, user_id, kind, ref_id, amount) \
         VALUES ($1, $2, $3, $4, $5) \
         ON CONFLICT (community_id, user_id, kind, ref_id) DO NOTHING",
    )
    .bind(community_id)
    .bind(user_id)
    .bind(kind)
    .bind(ref_id)
    .bind(amount as i32)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    if inserted == 0 {
        return Ok(());
    }

    let current_xp: Option<i64> = sqlx::query_scalar(
        "SELECT xp FROM community_member_xp \
         WHERE community_id = $1 AND user_id = $2 FOR UPDATE",
    )
    .bind(community_id)
    .bind(user_id)
    .fetch_optional(&mut *conn)
    .await?;
    let new_xp = current_xp.unwrap_or(0) + amount;
    let new_level = level_for_xp(new_xp);
    sqlx::query(
        "INSERT INTO community_member_xp (community_id, user_id, xp, level, updated_at) \
         VALUES ($1, $2, $3, $4, now()) \
         ON CONFLICT (community_id, user_id) DO UPDATE \
         SET xp = EXCLUDED.xp, level = EXCLUDED.level, updated_at = now()",
    )
    .bind(community_id)
    .bind(user_id)
    .bind(new_xp)
    .bind(new_level as i16)
    .execute(&mut *conn)
    .await?;

    let badge_level: Option<i16> = sqlx::query_scalar(
        "SELECT level FROM community_member_badges \
         WHERE community_id = $1 AND user_id = $2 FOR UPDATE",
    )
    .bind(community_id)
    .bind(user_id)
    .fetch_optional(&mut *conn)
    .await?;
    let should_auto_award = match badge_level {
        None => true,
        Some(current) => new_level > i64::from(current),
    };
    if should_auto_award {
        sqlx::query(
            "INSERT INTO community_member_badges \
                (community_id, user_id, level, awarded_by, awarded_at) \
             VALUES ($1, $2, $3, NULL, now()) \
             ON CONFLICT (community_id, user_id) DO UPDATE \
             SET level = EXCLUDED.level, awarded_by = NULL, awarded_at = now()",
        )
        .bind(community_id)
        .bind(user_id)
        .bind(new_level as i16)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// 发布作品：作者 +20 经验；并触发当日活跃 +10。
pub async fn award_work_published(
    conn: &mut sqlx::PgConnection,
    community_id: &str,
    author_id: &str,
    work_id: &str,
) -> Result<(), sqlx::Error> {
    award_xp(conn, community_id, author_id, "work", work_id, XP_WORK).await?;
    award_xp(
        conn,
        community_id,
        author_id,
        "active",
        &utc_today_string(),
        XP_ACTIVE_DAILY,
    )
    .await
}

/// 发表评论：作者 +5 经验；并触发当日活跃 +10。
pub async fn award_comment_created(
    conn: &mut sqlx::PgConnection,
    community_id: &str,
    author_id: &str,
    comment_id: &str,
) -> Result<(), sqlx::Error> {
    award_xp(
        conn,
        community_id,
        author_id,
        "comment",
        comment_id,
        XP_COMMENT,
    )
    .await?;
    award_xp(
        conn,
        community_id,
        author_id,
        "active",
        &utc_today_string(),
        XP_ACTIVE_DAILY,
    )
    .await
}

/// 作品获赞：作者 +5（每点赞者/作品一次，排除自赞；点赞者须为社区成员）；点赞者触发当日活跃 +10。
pub async fn award_like_received(
    conn: &mut sqlx::PgConnection,
    community_id: &str,
    author_id: &str,
    work_id: &str,
    liker_id: &str,
) -> Result<(), sqlx::Error> {
    if author_id == liker_id {
        return Ok(());
    }
    if !is_community_member(&mut *conn, community_id, liker_id).await? {
        return Ok(());
    }
    let like_ref = format!("{work_id}:{liker_id}");
    award_xp(conn, community_id, author_id, "like", &like_ref, XP_LIKE).await?;
    award_xp(
        conn,
        community_id,
        liker_id,
        "active",
        &utc_today_string(),
        XP_ACTIVE_DAILY,
    )
    .await
}

#[derive(Debug, Clone, FromRow)]
pub struct MemberXpRow {
    pub xp: i64,
    pub updated_at: OffsetDateTime,
}

/// 成员社区贡献经验与等级；目标须为当前社区成员，否则 404。
pub async fn member_xp(
    pool: &PgPool,
    community_id: &str,
    user_id: &str,
) -> Result<CommunityMemberXp, ApiError> {
    ensure_exists(pool, community_id).await?;
    let member: Option<i32> = sqlx::query_scalar(
        "SELECT 1 FROM community_members WHERE community_id = $1 AND user_id = $2",
    )
    .bind(community_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?;
    if member.is_none() {
        return Err(ApiError::NotFound);
    }
    let row: Option<MemberXpRow> = sqlx::query_as(
        "SELECT xp, updated_at FROM community_member_xp \
         WHERE community_id = $1 AND user_id = $2",
    )
    .bind(community_id)
    .bind(user_id)
    .fetch_optional(pool)
    .await?;
    let xp = row.as_ref().map(|row| row.xp).unwrap_or(0);
    let level = level_for_xp(xp);
    Ok(CommunityMemberXp {
        community_id: community_id.to_owned(),
        user_id: user_id.to_owned(),
        xp,
        level,
        next_level_xp: next_level_threshold(level),
        updated_at: row.map(|row| row.updated_at),
    })
}

//! 社区（契约 v5.0）：多社区资料、成员关系与社区角色。

use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool};
use time::OffsetDateTime;

use crate::api::dto::{Community, CommunityMember, CommunityMembership, MyCommunity};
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
}

impl From<MemberRow> for CommunityMember {
    fn from(row: MemberRow) -> Self {
        Self {
            last_active_at: row.user.last_active_at,
            user: row.user.into(),
            badge_count: row.badge_count,
            role: row.member_role,
            joined_at: row.joined_at,
        }
    }
}

const MEMBER_SELECT: &str = "SELECT u.id, u.nickname, u.initial, u.avatar_color, u.community_id, \
                                    u.last_active_at, u.comment_count, u.replies_received, \
                                    u.nickname_changed_at, u.role, u.deleted_at, \
                                    (SELECT count(*) FROM grants g WHERE g.user_id = u.id) AS badge_count, \
                                    m.role AS member_role, m.joined_at \
                             FROM community_members m JOIN users u ON u.id = m.user_id";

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
    let exists: Option<i32> = sqlx::query_scalar("SELECT 1 FROM communities WHERE id = $1")
        .bind(community_id)
        .fetch_optional(&mut *tx)
        .await?;
    if exists.is_none() {
        return Err(ApiError::NotFound);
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

//! 用户领域：读取、登录时自动建号（A-01）、昵称与头像默认值。

use sha2::{Digest, Sha256};
use sqlx::{FromRow, PgPool};
use time::{Duration, OffsetDateTime};

use crate::api::dto::{ProfileStats, User};
use crate::error::ApiError;

pub mod handler;

/// MVP 单社区（契约 data-model.md）。
pub const DEFAULT_COMMUNITY_ID: &str = "c1";

/// 8 个系统头像色，不做上传（v1.1）。
pub const AVATAR_COLORS: [&str; 8] = [
    "#F97316", "#EF4444", "#8B5CF6", "#0EA5E9", "#10B981", "#F59E0B", "#EC4899", "#64748B",
];

const COLUMNS: &str = "id, nickname, initial, avatar_color, community_id, last_active_at, \
                       comment_count, replies_received, nickname_changed_at, role, deleted_at";

/// 用户角色（契约 v4.0）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "user_role", rename_all = "lowercase")]
pub enum UserRole {
    Member,
    Moderator,
    Operator,
}

/// 权限点（契约 v4.6）：角色 → 权限的 RBAC 映射。
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum Permission {
    #[serde(rename = "reports:read")]
    ReportsRead,
    #[serde(rename = "reports:resolve")]
    ReportsResolve,
    #[serde(rename = "roles:manage")]
    RolesManage,
}

impl UserRole {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "member" => Some(Self::Member),
            "moderator" => Some(Self::Moderator),
            "operator" => Some(Self::Operator),
            _ => None,
        }
    }

    /// 角色拥有的权限集合（契约 v4.6 的权限矩阵）。
    pub fn permissions(self) -> &'static [Permission] {
        match self {
            Self::Member => &[],
            Self::Moderator => &[Permission::ReportsRead, Permission::ReportsResolve],
            Self::Operator => &[
                Permission::ReportsRead,
                Permission::ReportsResolve,
                Permission::RolesManage,
            ],
        }
    }

    pub fn has(self, permission: Permission) -> bool {
        self.permissions().contains(&permission)
    }

    pub fn can_moderate(self) -> bool {
        self.has(Permission::ReportsRead)
    }

    pub fn can_manage_roles(self) -> bool {
        self.has(Permission::RolesManage)
    }
}

#[derive(Debug, Clone, FromRow)]
pub struct UserRow {
    pub id: String,
    pub nickname: String,
    pub initial: String,
    pub avatar_color: String,
    pub community_id: String,
    pub last_active_at: OffsetDateTime,
    pub comment_count: i32,
    pub replies_received: i32,
    pub nickname_changed_at: Option<OffsetDateTime>,
    pub role: UserRole,
    pub deleted_at: Option<OffsetDateTime>,
}

impl UserRow {
    pub fn into_dto(self) -> User {
        self.into()
    }
}

pub async fn find_by_id(pool: &PgPool, id: &str) -> Result<Option<UserRow>, sqlx::Error> {
    let sql = format!("SELECT {COLUMNS} FROM users WHERE id = $1 AND deleted_at IS NULL");
    sqlx::query_as::<_, UserRow>(&sql)
        .bind(id)
        .fetch_optional(pool)
        .await
}

pub async fn find_by_phone(pool: &PgPool, phone: &str) -> Result<Option<UserRow>, sqlx::Error> {
    let sql = "SELECT u.id, u.nickname, u.initial, u.avatar_color, u.community_id, \
                      u.last_active_at, u.comment_count, u.replies_received, u.nickname_changed_at, \
                      u.role, u.deleted_at \
               FROM users u JOIN user_identities i ON i.user_id = u.id \
               WHERE i.phone = $1 AND u.deleted_at IS NULL";
    sqlx::query_as::<_, UserRow>(sql)
        .bind(phone)
        .fetch_optional(pool)
        .await
}

/// 批量取用户，供评论等列表接口一次取作者，避免 N+1。
pub async fn find_many(
    pool: &PgPool,
    ids: &[String],
) -> Result<std::collections::HashMap<String, UserRow>, sqlx::Error> {
    if ids.is_empty() {
        return Ok(std::collections::HashMap::new());
    }
    let sql = format!("SELECT {COLUMNS} FROM users WHERE id = ANY($1)");
    let rows = sqlx::query_as::<_, UserRow>(&sql)
        .bind(ids)
        .fetch_all(pool)
        .await?;
    Ok(rows.into_iter().map(|row| (row.id.clone(), row)).collect())
}

/// 登录：手机号已存在则返回用户，否则自动建号（A-01）。
///
/// 并发安全：昵称冲突时换后缀重试；手机号被并发建出时直接复用。
pub async fn find_or_create_by_phone(pool: &PgPool, phone: &str) -> Result<UserRow, sqlx::Error> {
    if let Some(user) = find_by_phone(pool, phone).await? {
        return Ok(user);
    }

    let base = default_nickname(phone);
    let avatar_color = avatar_color_for(phone);

    for attempt in 0..8u8 {
        let nickname = if attempt == 0 {
            base.clone()
        } else {
            format!("{base}{}", nickname_suffix(phone, attempt))
        };
        let initial = initial_of(&nickname);
        let id = new_user_id();

        match insert_with_identity(pool, &id, &nickname, &initial, &avatar_color, phone).await {
            Ok(()) => return find_by_id(pool, &id).await?.ok_or(sqlx::Error::RowNotFound),
            Err(error) if is_unique_violation(&error) => {
                // 同一手机号被并发登录抢先建号：复用对方的用户。
                if let Some(user) = find_by_phone(pool, phone).await? {
                    return Ok(user);
                }
                // 否则是昵称唯一索引冲突，换后缀重试。
            }
            Err(error) => return Err(error),
        }
    }

    Err(sqlx::Error::Protocol(
        "无法生成唯一昵称（超过重试次数）".to_owned(),
    ))
}

async fn insert_with_identity(
    pool: &PgPool,
    id: &str,
    nickname: &str,
    initial: &str,
    avatar_color: &str,
    phone: &str,
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query(
        "INSERT INTO users (id, nickname, initial, avatar_color, community_id)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(id)
    .bind(nickname)
    .bind(initial)
    .bind(avatar_color)
    .bind(DEFAULT_COMMUNITY_ID)
    .execute(&mut *tx)
    .await?;
    sqlx::query("INSERT INTO user_identities (user_id, phone) VALUES ($1, $2)")
        .bind(id)
        .bind(phone)
        .execute(&mut *tx)
        .await?;
    tx.commit().await
}

fn is_unique_violation(error: &sqlx::Error) -> bool {
    matches!(error, sqlx::Error::Database(db) if db.is_unique_violation())
}

pub fn new_user_id() -> String {
    format!("u_{}", uuid::Uuid::new_v4().simple())
}

/// 默认昵称：`用户` + 手机号后 4 位（A-01）。
pub fn default_nickname(phone: &str) -> String {
    let digits: String = phone.chars().filter(char::is_ascii_digit).collect();
    let tail: String = digits
        .chars()
        .skip(digits.chars().count().saturating_sub(4))
        .collect();
    format!("用户{tail}")
}

/// 昵称冲突时的 4 位十六进制后缀，稳定可复现。
pub fn nickname_suffix(phone: &str, attempt: u8) -> String {
    let digest = Sha256::digest(format!("{phone}:{attempt}").as_bytes());
    format!("{:02x}{:02x}", digest[0], digest[1])
}

/// 首字（中文取第一个字符，拉丁字母取大写）。
pub fn initial_of(nickname: &str) -> String {
    nickname
        .chars()
        .find(|character| !character.is_whitespace())
        .map(|first| first.to_uppercase().collect::<String>())
        .unwrap_or_else(|| "用".to_owned())
}

/// 按手机号稳定映射到 8 色之一，同一个人颜色不变。
pub fn avatar_color_for(phone: &str) -> String {
    let digest = Sha256::digest(phone.as_bytes());
    AVATAR_COLORS[usize::from(digest[0]) % AVATAR_COLORS.len()].to_owned()
}

/// 昵称长度约束。
pub const NICKNAME_MIN_CHARS: usize = 2;
pub const NICKNAME_MAX_CHARS: usize = 20;
/// 昵称修改冷却期（天）。
pub const NICKNAME_COOLDOWN_DAYS: i64 = 30;

/// 用户列表（契约 v4.6）：按创建时间倒序，可按角色过滤，排除已注销。
pub async fn list(
    pool: &PgPool,
    role: Option<UserRole>,
    limit: i64,
    before: Option<(OffsetDateTime, &str)>,
) -> Result<Vec<UserRow>, sqlx::Error> {
    let (before_at, before_id) = match before {
        Some((at, id)) => (Some(at), Some(id)),
        None => (None, None),
    };
    let sql = format!(
        "SELECT {COLUMNS} FROM users \
         WHERE deleted_at IS NULL \
           AND ($1::user_role IS NULL OR role = $1) \
           AND ($2::timestamptz IS NULL \
                OR created_at < $2 \
                OR (created_at = $2 AND id < $3::text)) \
         ORDER BY created_at DESC, id DESC \
         LIMIT $4"
    );
    sqlx::query_as::<_, UserRow>(&sql)
        .bind(role)
        .bind(before_at)
        .bind(before_id)
        .bind(limit)
        .fetch_all(pool)
        .await
}

/// 用户列表游标解析：返回该用户的创建时间（已注销/不存在返回 None）。
pub async fn cursor_time(
    pool: &PgPool,
    user_id: &str,
) -> Result<Option<OffsetDateTime>, sqlx::Error> {
    sqlx::query_scalar("SELECT created_at FROM users WHERE id = $1 AND deleted_at IS NULL")
        .bind(user_id)
        .fetch_optional(pool)
        .await
}

/// 昵称校验：按原样 2–20 字（不 trim，保持与契约 minLength/maxLength 一致）。
///
/// 控制字符（含 NUL，PostgreSQL text 不接受）替换为空格而不是拒绝：
/// 契约只限制长度，拒绝会让 schema-valid 请求得到 400。
pub fn validate_nickname(value: &str) -> Result<String, ApiError> {
    let length = value.chars().count();
    if !(NICKNAME_MIN_CHARS..=NICKNAME_MAX_CHARS).contains(&length) {
        return Err(ApiError::Invalid("昵称需 2–20 个字符"));
    }
    Ok(value
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect())
}

/// 查询用户的密码哈希（旧的无密码账号为 `None`）。
pub async fn password_hash_for(
    pool: &PgPool,
    user_id: &str,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(pool)
        .await
        .map(Option::flatten)
}

/// 更新密码哈希并撤销会话（契约 v4.9）。
///
/// `keep_token_hash` 为 `Some` 时保留该 token（修改密码时保留当前会话）；
/// `None` 时撤销全部会话（重置密码）。
pub async fn update_password(
    pool: &PgPool,
    user_id: &str,
    password_hash: &str,
    keep_token_hash: Option<&[u8]>,
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("UPDATE users SET password_hash = $2 WHERE id = $1")
        .bind(user_id)
        .bind(password_hash)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "DELETE FROM session_tokens \
         WHERE user_id = $1 AND ($2::bytea IS NULL OR token_hash <> $2)",
    )
    .bind(user_id)
    .bind(keep_token_hash)
    .execute(&mut *tx)
    .await?;
    tx.commit().await
}

/// 注册新用户（契约 v4.4 / v4.8）：手机号 + 昵称唯一，保存密码哈希，成功后由调用方签发 token。
pub async fn register(
    pool: &PgPool,
    phone: &str,
    nickname: &str,
    password_hash: &str,
) -> Result<UserRow, ApiError> {
    let nickname = validate_nickname(nickname)?;
    let initial = initial_of(&nickname);
    let avatar_color = avatar_color_for(phone);
    let id = new_user_id();

    let mut tx = pool.begin().await?;

    let phone_taken =
        sqlx::query_scalar::<_, i32>("SELECT 1 FROM user_identities WHERE phone = $1")
            .bind(phone)
            .fetch_optional(&mut *tx)
            .await?;
    if phone_taken.is_some() {
        return Err(ApiError::PhoneExists);
    }

    let inserted = sqlx::query(
        "INSERT INTO users (id, nickname, initial, avatar_color, community_id, \
                            nickname_changed_at, password_hash) \
         VALUES ($1, $2, $3, $4, $5, now(), $6)",
    )
    .bind(&id)
    .bind(&nickname)
    .bind(&initial)
    .bind(&avatar_color)
    .bind(DEFAULT_COMMUNITY_ID)
    .bind(password_hash)
    .execute(&mut *tx)
    .await;

    match inserted {
        Ok(_) => {}
        Err(error) if is_unique_violation(&error) => return Err(ApiError::NicknameTaken),
        Err(error) => return Err(ApiError::Db(error)),
    }

    let identity = sqlx::query("INSERT INTO user_identities (user_id, phone) VALUES ($1, $2)")
        .bind(&id)
        .bind(phone)
        .execute(&mut *tx)
        .await;

    match identity {
        Ok(_) => {}
        Err(error) if is_unique_violation(&error) => return Err(ApiError::PhoneExists),
        Err(error) => return Err(ApiError::Db(error)),
    }

    // 新用户自动加入主社区（成员）
    sqlx::query(
        "INSERT INTO community_members (community_id, user_id, role) VALUES ($1, $2, 'member') \
         ON CONFLICT (community_id, user_id) DO NOTHING",
    )
    .bind(DEFAULT_COMMUNITY_ID)
    .bind(&id)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    find_by_id(pool, &id).await?.ok_or(ApiError::NotFound)
}

/// 把用户提升为 `operator`（登录时按 `OPERATOR_PHONES` 引导）。
pub async fn promote_to_operator(pool: &PgPool, user_id: &str) -> Result<UserRow, sqlx::Error> {
    sqlx::query("UPDATE users SET role = 'operator' WHERE id = $1 AND role <> 'operator'")
        .bind(user_id)
        .execute(pool)
        .await?;
    find_by_id(pool, user_id)
        .await?
        .ok_or(sqlx::Error::RowNotFound)
}

/// 设置用户角色（仅 operator 可调用，路由层已校验）。
pub async fn set_role(
    pool: &PgPool,
    user_id: &str,
    role: UserRole,
) -> Result<Option<UserRow>, sqlx::Error> {
    sqlx::query("UPDATE users SET role = $2 WHERE id = $1")
        .bind(user_id)
        .bind(role)
        .execute(pool)
        .await?;
    find_by_id(pool, user_id).await
}

/// 注销账号（契约 v4.2）：匿名化资料、删除手机号与会话、软删除作品。
///
/// 评论保留（作者显示为「已注销用户」），徽章与举报记录保留，手机号可重新注册。
pub async fn delete_account(pool: &PgPool, user_id: &str) -> Result<(), sqlx::Error> {
    let suffix: String = user_id
        .chars()
        .rev()
        .take(12)
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    let nickname = format!("已注销用户{suffix}");

    let mut tx = pool.begin().await?;

    sqlx::query(
        "UPDATE users SET nickname = $2, initial = '注', avatar_color = '#64748B', \
                          role = 'member', deleted_at = now() \
         WHERE id = $1 AND deleted_at IS NULL",
    )
    .bind(user_id)
    .bind(&nickname)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        "UPDATE works SET deleted_at = now(), updated_at = now() \
                 WHERE author_id = $1 AND deleted_at IS NULL",
    )
    .bind(user_id)
    .execute(&mut *tx)
    .await?;

    sqlx::query("DELETE FROM user_identities WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;

    sqlx::query("DELETE FROM session_tokens WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;

    // 社区：删自己的成员行（含 owner）；失去 owner 的社区把角色转给最早加入的其他成员
    let owned_communities: Vec<String> = sqlx::query_scalar(
        "SELECT community_id FROM community_members WHERE user_id = $1 AND role = 'owner'",
    )
    .bind(user_id)
    .fetch_all(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM community_members WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM community_member_badges WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM community_xp_events WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM community_member_xp WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await?;
    for community_id in owned_communities {
        let next: Option<String> = sqlx::query_scalar(
            "SELECT user_id FROM community_members WHERE community_id = $1 \
             ORDER BY joined_at ASC, user_id ASC LIMIT 1",
        )
        .bind(&community_id)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(next) = next {
            sqlx::query(
                "UPDATE community_members SET role = 'owner' \
                 WHERE community_id = $1 AND user_id = $2",
            )
            .bind(&community_id)
            .bind(&next)
            .execute(&mut *tx)
            .await?;
        }
    }

    tx.commit().await
}

/// 资料编辑：昵称 2–20 字、全局唯一、30 天内只能改一次（system-design.md §5.9）。
///
/// 只改头像时不受 30 天限制，也不刷新 `nicknameChangedAt`。
pub async fn update_profile(
    pool: &PgPool,
    user: &UserRow,
    nickname: &str,
    avatar_color: &str,
) -> Result<UserRow, ApiError> {
    let nickname = validate_nickname(nickname)?;
    if !AVATAR_COLORS.contains(&avatar_color) {
        return Err(ApiError::Invalid("头像颜色不在可选范围内"));
    }

    let renamed = nickname != user.nickname;
    if renamed && let Some(changed_at) = user.nickname_changed_at {
        let unlock_at = changed_at + Duration::days(NICKNAME_COOLDOWN_DAYS);
        if unlock_at > OffsetDateTime::now_utc() {
            return Err(ApiError::NicknameLocked);
        }
    }

    let initial = if renamed {
        initial_of(&nickname)
    } else {
        user.initial.clone()
    };

    let result = sqlx::query(
        "UPDATE users SET nickname = $2, initial = $3, avatar_color = $4, \
             nickname_changed_at = CASE WHEN nickname IS DISTINCT FROM $2 THEN now() \
                                        ELSE nickname_changed_at END \
         WHERE id = $1",
    )
    .bind(&user.id)
    .bind(&nickname)
    .bind(&initial)
    .bind(avatar_color)
    .execute(pool)
    .await;

    match result {
        Ok(_) => {}
        // 并发改名的唯一索引兜底
        Err(error) if is_unique_violation(&error) => return Err(ApiError::NicknameTaken),
        Err(error) => return Err(ApiError::Db(error)),
    }

    find_by_id(pool, &user.id).await?.ok_or(ApiError::NotFound)
}

/// 我的主页统计：只统计已发布作品。
pub async fn profile_stats(pool: &PgPool, user_id: &str) -> Result<ProfileStats, sqlx::Error> {
    #[derive(FromRow)]
    struct StatsRow {
        work_count: i64,
        article_count: i64,
        video_count: i64,
        total_unique_views: i64,
        total_saves: i64,
    }

    let row = sqlx::query_as::<_, StatsRow>(
        "SELECT count(*)::bigint AS work_count, \
                count(*) FILTER (WHERE w.kind = 'article')::bigint AS article_count, \
                count(*) FILTER (WHERE w.kind = 'video')::bigint AS video_count, \
                COALESCE(sum(s.unique_views), 0)::bigint AS total_unique_views, \
                COALESCE(sum(s.saved_by), 0)::bigint AS total_saves \
         FROM works w LEFT JOIN article_stats s ON s.article_id = w.id \
         WHERE w.author_id = $1 AND w.status = 'published'",
    )
    .bind(user_id)
    .fetch_one(pool)
    .await?;

    Ok(ProfileStats {
        work_count: row.work_count,
        article_count: row.article_count,
        video_count: row.video_count,
        total_unique_views: row.total_unique_views,
        total_saves: row.total_saves,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_nickname_uses_last_four_digits() {
        assert_eq!(default_nickname("13812341234"), "用户1234");
        assert_eq!(default_nickname("1234"), "用户1234");
        assert_eq!(default_nickname("1"), "用户1");
    }

    #[test]
    fn initial_is_first_char() {
        assert_eq!(initial_of("用户1234"), "用");
        assert_eq!(initial_of("alice"), "A");
        assert_eq!(initial_of(""), "用");
    }

    #[test]
    fn avatar_color_is_stable_and_from_palette() {
        let first = avatar_color_for("13800001234");
        assert_eq!(first, avatar_color_for("13800001234"));
        assert!(AVATAR_COLORS.contains(&first.as_str()));
    }

    #[test]
    fn nickname_suffix_is_four_hex_chars() {
        let suffix = nickname_suffix("13800001234", 1);
        assert_eq!(suffix.len(), 4);
        assert!(suffix.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(suffix, nickname_suffix("13800001234", 2));
    }

    #[test]
    fn generated_ids_are_unique() {
        assert_ne!(new_user_id(), new_user_id());
        assert!(new_user_id().starts_with("u_"));
    }
}

//! 认证：手机号校验、token 签发与校验、`AuthUser` / `MaybeUser` 提取器。

use axum::extract::FromRequestParts;
use axum::http::HeaderMap;
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};

use crate::api::AppState;
use crate::error::ApiError;
use crate::users::{self, UserRow};

pub mod password;

/// 会话 token 的有效期（天），见 system-design.md §5.1。
pub const DEFAULT_TOKEN_TTL_DAYS: i64 = 30;

/// 32 字节随机 token（两个 UUIDv4 拼接为 64 位十六进制），明文只返回给客户端一次。
pub fn new_token() -> String {
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

/// 库里只存 sha256(token)。
pub fn hash_token(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

pub async fn issue_token(
    pool: &PgPool,
    user_id: &str,
    ttl_days: i64,
) -> Result<String, sqlx::Error> {
    let token = new_token();
    let expires_at = OffsetDateTime::now_utc() + Duration::days(ttl_days);
    sqlx::query("INSERT INTO session_tokens (token_hash, user_id, expires_at) VALUES ($1, $2, $3)")
        .bind(hash_token(&token))
        .bind(user_id)
        .bind(expires_at)
        .execute(pool)
        .await?;
    Ok(token)
}

/// 刷新 token（契约 v4.1）：旧 token 立即失效，有效期从刷新时刻重新计算。
///
/// 在一个事务里 `DELETE ... RETURNING` 消费旧 token，保证并发刷新只有一个成功。
/// 过期 / 不存在 / 已失效返回 `None`。
pub async fn rotate_token(
    pool: &PgPool,
    old_token: &str,
    ttl_days: i64,
) -> Result<Option<(UserRow, String)>, sqlx::Error> {
    let mut tx = pool.begin().await?;

    let user_id: Option<String> = sqlx::query_scalar(
        "DELETE FROM session_tokens \
         WHERE token_hash = $1 AND expires_at > now() \
         RETURNING user_id",
    )
    .bind(hash_token(old_token))
    .fetch_optional(&mut *tx)
    .await?;

    let Some(user_id) = user_id else {
        return Ok(None);
    };

    // 活跃度节流更新（最多 5 分钟一次）
    sqlx::query(
        "UPDATE users SET last_active_at = now() \
         WHERE id = $1 AND last_active_at < now() - interval '5 minutes'",
    )
    .bind(&user_id)
    .execute(&mut *tx)
    .await?;

    let token = new_token();
    let expires_at = OffsetDateTime::now_utc() + Duration::days(ttl_days);
    sqlx::query("INSERT INTO session_tokens (token_hash, user_id, expires_at) VALUES ($1, $2, $3)")
        .bind(hash_token(&token))
        .bind(&user_id)
        .bind(expires_at)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;

    let user = users::find_by_id(pool, &user_id)
        .await?
        .ok_or(sqlx::Error::RowNotFound)?;
    Ok(Some((user, token)))
}

/// 校验 token 并返回当前用户；过期或不存在返回 `None`。
pub async fn authenticate(state: &AppState, token: &str) -> Result<Option<UserRow>, sqlx::Error> {
    let user_id: Option<String> = sqlx::query_scalar(
        "UPDATE session_tokens SET last_used_at = now() \
         WHERE token_hash = $1 AND expires_at > now() \
         RETURNING user_id",
    )
    .bind(hash_token(token))
    .fetch_optional(&state.pool)
    .await?;

    let Some(user_id) = user_id else {
        return Ok(None);
    };

    // 活跃度节流更新（最多 5 分钟一次），供社区成员排序使用。
    sqlx::query(
        "UPDATE users SET last_active_at = now() \
         WHERE id = $1 AND last_active_at < now() - interval '5 minutes'",
    )
    .bind(&user_id)
    .execute(&state.pool)
    .await?;

    users::find_by_id(&state.pool, &user_id).await
}

/// 契约 `^1\d{10}$`：11 位、以 1 开头、全为数字。
pub fn normalize_phone(raw: &str) -> Result<String, ApiError> {
    let phone = raw.trim();
    let valid =
        phone.len() == 11 && phone.starts_with('1') && phone.chars().all(|c| c.is_ascii_digit());
    if valid {
        Ok(phone.to_owned())
    } else {
        Err(ApiError::InvalidPhone)
    }
}

pub fn bearer_from_headers(headers: &HeaderMap) -> Option<String> {
    let value = headers.get(AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    if scheme.eq_ignore_ascii_case("bearer") && !token.trim().is_empty() {
        Some(token.trim().to_owned())
    } else {
        None
    }
}

/// 已登录用户；缺失或失效返回 401。
pub struct AuthUser(pub UserRow);

/// 可选登录：游客为 `None`，读接口使用。
pub struct MaybeUser(pub Option<UserRow>);

impl FromRequestParts<AppState> for MaybeUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let Some(token) = bearer_from_headers(&parts.headers) else {
            return Ok(MaybeUser(None));
        };
        match authenticate(state, &token).await {
            Ok(user) => Ok(MaybeUser(user)),
            Err(error) => Err(ApiError::Db(error)),
        }
    }
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        match MaybeUser::from_request_parts(parts, state).await? {
            MaybeUser(Some(user)) => Ok(AuthUser(user)),
            MaybeUser(None) => Err(ApiError::Unauthorized),
        }
    }
}

/// 社区管理员（`moderator` 或 `operator`）：可审核举报。
pub struct Moderator(pub UserRow);

/// 运营（仅 `operator`）：可修改用户角色。
pub struct Operator(pub UserRow);

impl FromRequestParts<AppState> for Moderator {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let AuthUser(user) = AuthUser::from_request_parts(parts, state).await?;
        if user.role.can_moderate() {
            Ok(Moderator(user))
        } else {
            Err(ApiError::Forbidden)
        }
    }
}

impl FromRequestParts<AppState> for Operator {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let AuthUser(user) = AuthUser::from_request_parts(parts, state).await?;
        if user.role.can_manage_roles() {
            Ok(Operator(user))
        } else {
            Err(ApiError::Forbidden)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_is_hex_and_hash_is_sha256() {
        let token = new_token();
        assert_eq!(token.len(), 64);
        assert!(token.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(hash_token(&token).len(), 32);
        assert_ne!(new_token(), new_token());
    }

    #[test]
    fn phone_must_match_contract_pattern() {
        assert_eq!(normalize_phone(" 13800001234 ").unwrap(), "13800001234");
        for bad in [
            "",
            "1380000123",
            "23800001234",
            "1380000123a",
            "+8613800001234",
        ] {
            assert!(normalize_phone(bad).is_err(), "should reject {bad:?}");
        }
    }

    #[test]
    fn bearer_parsing_is_case_insensitive() {
        let mut headers = HeaderMap::new();
        headers.insert(AUTHORIZATION, "Bearer abc123".parse().unwrap());
        assert_eq!(bearer_from_headers(&headers).as_deref(), Some("abc123"));

        headers.insert(AUTHORIZATION, "bearer xyz".parse().unwrap());
        assert_eq!(bearer_from_headers(&headers).as_deref(), Some("xyz"));

        headers.insert(AUTHORIZATION, "Basic abc".parse().unwrap());
        assert_eq!(bearer_from_headers(&headers), None);
    }
}

//! HTTP DTO：字段与 `openapi.yaml` 的 schema 一一对应（camelCase）。

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use super::ts;
use crate::users::UserRow;

/// `#/components/schemas/User`
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct User {
    pub id: String,
    pub nickname: String,
    pub initial: String,
    pub avatar_color: String,
    pub community_id: String,
    #[serde(with = "ts")]
    pub last_active_at: OffsetDateTime,
    pub comment_count: i32,
    pub replies_received: i32,
    #[serde(with = "ts::option")]
    pub nickname_changed_at: Option<OffsetDateTime>,
}

impl From<UserRow> for User {
    fn from(row: UserRow) -> Self {
        Self {
            id: row.id,
            nickname: row.nickname,
            initial: row.initial,
            avatar_color: row.avatar_color,
            community_id: row.community_id,
            last_active_at: row.last_active_at,
            comment_count: row.comment_count,
            replies_received: row.replies_received,
            nickname_changed_at: row.nickname_changed_at,
        }
    }
}

/// `#/components/schemas/Session`
///
/// 契约里 `Session` 只声明 `signedIn` / `user`，没有 token 字段（G-14）：
/// 登录响应额外带 `token`（OpenAPI 默认允许额外字段），其他场景不序列化。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub signed_in: bool,
    pub user: Option<User>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
}

/// `POST /auth/login` 请求体。契约只强制 `phone`；`code` 是 G-14 的补充字段。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginRequest {
    pub phone: String,
    #[serde(default)]
    pub code: Option<String>,
}

/// `/healthz`（不在契约内，运维用）。
#[derive(Debug, Serialize)]
pub struct Health {
    pub status: &'static str,
    pub db: &'static str,
    pub version: &'static str,
}

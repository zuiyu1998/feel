//! 统一错误类型：HTTP 状态码 + 契约错误码 `{ code, message }`。

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("unauthorized")]
    Unauthorized,
    #[error("invalid_phone")]
    InvalidPhone,
    /// 密码不符合规则（契约 v4.8）。
    #[error("invalid_password")]
    InvalidPassword,
    /// 登录密码错误（契约 v4.8）。
    #[error("invalid_credentials")]
    InvalidCredentials,
    /// 验证码不正确（重置密码，契约 v4.9）。
    #[error("invalid_code")]
    InvalidCode,
    /// 修改密码时当前密码不正确（契约 v4.9）。
    #[error("invalid_current_password")]
    InvalidCurrentPassword,
    #[error("not_found")]
    NotFound,
    #[error("forbidden")]
    Forbidden,
    /// 契约特例：游客点赞返回 `like_requires_login`（authorization.md §3）。
    #[error("like_requires_login")]
    LikeRequiresLogin,
    #[error("comment_empty")]
    CommentEmpty,
    #[error("comment_too_long")]
    CommentTooLong,
    #[error("nickname_taken")]
    NicknameTaken,
    #[error("nickname_locked")]
    NicknameLocked,
    /// 已发布作品不可编辑（契约 v1.2）。
    #[error("work_locked")]
    WorkLocked,
    /// 重复发布（契约 v1.2）。
    #[error("already_published")]
    AlreadyPublished,
    /// 触发限流（契约 v1.2 的 429）。
    #[error("rate_limited")]
    RateLimited,
    /// 同一用户对同一评论已有待处理举报（契约 v3.0）。
    #[error("already_reported")]
    AlreadyReported,
    /// 举报已处理过（契约 v3.0）。
    #[error("already_resolved")]
    AlreadyResolved,
    /// 下架非已发布作品（契约 v3.0）。
    #[error("not_published")]
    NotPublished,
    /// 上传文件不合法（契约 v4.3）。
    #[error("{0}")]
    InvalidFile(&'static str),
    /// 文件类型不支持（契约 v4.3）。
    #[error("unsupported_media_type")]
    UnsupportedMediaType,
    /// 文件过大（契约 v4.3）。
    #[error("payload_too_large")]
    PayloadTooLarge,
    /// 注册时手机号已存在（契约 v4.4）。
    #[error("phone_exists")]
    PhoneExists,
    /// 登录未注册手机号（契约 v4.4）。
    #[error("account_not_found")]
    AccountNotFound,
    /// 不是目标社区成员（发帖/导入，契约 v5.0）。
    #[error("not_community_member")]
    NotCommunityMember,
    /// 社区 owner 不能直接退出（契约 v5.0）。
    #[error("owner_cannot_leave")]
    OwnerCannotLeave,
    /// 退出主社区后没有其他已加入社区（契约 v5.0）。
    #[error("home_community_locked")]
    HomeCommunityLocked,
    /// 社区名称已被占用（契约 v5.1）。
    #[error("community_name_taken")]
    CommunityNameTaken,
    /// 用户拥有的社区数量已达上限（契约 v5.1）。
    #[error("community_limit_reached")]
    CommunityLimitReached,
    /// 社区置顶数量已达上限（契约 v5.1）。
    #[error("pin_limit_reached")]
    PinLimitReached,
    /// 用户已被该社区封禁（契约 v5.2）。
    #[error("community_banned")]
    CommunityBanned,
    /// 用户在该社区被禁言（契约 v5.2）。
    #[error("community_muted")]
    CommunityMuted,
    /// 社区已归档，当前只读（契约 v5.3）。
    #[error("community_archived")]
    CommunityArchived,
    /// 其它参数校验失败：统一 `400 invalid_request`，message 说明具体原因。
    #[error("{0}")]
    Invalid(&'static str),
    /// 请求体无法解析等通用 400。
    #[error("invalid_request")]
    InvalidRequest,
    /// 内部错误（如密码哈希失败，不暴露细节）。
    #[error("internal")]
    Internal,
    #[error(transparent)]
    Db(#[from] sqlx::Error),
    #[error(transparent)]
    Json(#[from] axum::extract::rejection::JsonRejection),
}

#[derive(Debug, Serialize)]
struct ErrorBody {
    code: &'static str,
    message: &'static str,
}

impl ApiError {
    /// 契约 `endpoints.md §2` 的错误码。
    pub fn code(&self) -> &'static str {
        match self {
            ApiError::Unauthorized => "unauthorized",
            ApiError::LikeRequiresLogin => "like_requires_login",
            ApiError::CommentEmpty => "comment_empty",
            ApiError::CommentTooLong => "comment_too_long",
            ApiError::NicknameTaken => "nickname_taken",
            ApiError::NicknameLocked => "nickname_locked",
            ApiError::WorkLocked => "work_locked",
            ApiError::AlreadyPublished => "already_published",
            ApiError::RateLimited => "rate_limited",
            ApiError::AlreadyReported => "already_reported",
            ApiError::AlreadyResolved => "already_resolved",
            ApiError::NotPublished => "not_published",
            ApiError::InvalidFile(_) => "invalid_file",
            ApiError::UnsupportedMediaType => "unsupported_media_type",
            ApiError::PayloadTooLarge => "payload_too_large",
            ApiError::PhoneExists => "phone_exists",
            ApiError::AccountNotFound => "account_not_found",
            ApiError::NotCommunityMember => "not_community_member",
            ApiError::OwnerCannotLeave => "owner_cannot_leave",
            ApiError::HomeCommunityLocked => "home_community_locked",
            ApiError::CommunityNameTaken => "community_name_taken",
            ApiError::CommunityLimitReached => "community_limit_reached",
            ApiError::PinLimitReached => "pin_limit_reached",
            ApiError::CommunityBanned => "community_banned",
            ApiError::CommunityMuted => "community_muted",
            ApiError::CommunityArchived => "community_archived",
            ApiError::InvalidPhone => "invalid_phone",
            ApiError::InvalidPassword => "invalid_password",
            ApiError::InvalidCredentials => "invalid_credentials",
            ApiError::InvalidCode => "invalid_code",
            ApiError::InvalidCurrentPassword => "invalid_current_password",
            ApiError::NotFound => "not_found",
            ApiError::Forbidden => "forbidden",
            ApiError::InvalidRequest | ApiError::Json(_) | ApiError::Invalid(_) => {
                "invalid_request"
            }
            ApiError::Db(_) | ApiError::Internal => "internal",
        }
    }

    pub fn status(&self) -> StatusCode {
        match self {
            ApiError::Unauthorized
            | ApiError::LikeRequiresLogin
            | ApiError::InvalidCredentials
            | ApiError::InvalidCode => StatusCode::UNAUTHORIZED,
            ApiError::Forbidden
            | ApiError::NotCommunityMember
            | ApiError::CommunityBanned
            | ApiError::CommunityMuted
            | ApiError::CommunityArchived => StatusCode::FORBIDDEN,
            ApiError::NotFound | ApiError::AccountNotFound => StatusCode::NOT_FOUND,
            ApiError::InvalidPhone
            | ApiError::InvalidPassword
            | ApiError::InvalidCurrentPassword
            | ApiError::InvalidRequest
            | ApiError::CommentEmpty
            | ApiError::CommentTooLong
            | ApiError::InvalidFile(_)
            | ApiError::Invalid(_)
            | ApiError::Json(_) => StatusCode::BAD_REQUEST,
            ApiError::NicknameTaken | ApiError::NicknameLocked | ApiError::PhoneExists => {
                StatusCode::CONFLICT
            }
            ApiError::WorkLocked
            | ApiError::AlreadyPublished
            | ApiError::OwnerCannotLeave
            | ApiError::HomeCommunityLocked
            | ApiError::CommunityNameTaken
            | ApiError::CommunityLimitReached
            | ApiError::PinLimitReached => StatusCode::CONFLICT,
            ApiError::AlreadyReported | ApiError::AlreadyResolved | ApiError::NotPublished => {
                StatusCode::CONFLICT
            }
            ApiError::RateLimited => StatusCode::TOO_MANY_REQUESTS,
            ApiError::UnsupportedMediaType => StatusCode::UNSUPPORTED_MEDIA_TYPE,
            ApiError::PayloadTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            ApiError::Db(_) | ApiError::Internal => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    pub fn message(&self) -> &'static str {
        match self {
            ApiError::Unauthorized => "请先登录",
            ApiError::LikeRequiresLogin => "请先登录后再点赞",
            ApiError::CommentEmpty => "评论内容不能为空",
            ApiError::CommentTooLong => "评论最多 200 字",
            ApiError::InvalidPhone => "手机号格式不正确",
            ApiError::InvalidPassword => "密码需 8–64 个字符",
            ApiError::InvalidCode => "验证码不正确",
            ApiError::InvalidCurrentPassword => "当前密码不正确",
            ApiError::InvalidCredentials => "手机号或密码不正确",
            ApiError::NotFound => "资源不存在",
            ApiError::Forbidden => "没有操作权限",
            ApiError::NicknameTaken => "昵称已被占用",
            ApiError::NicknameLocked => "昵称 30 天内只能修改一次",
            ApiError::WorkLocked => "作品已发布，不能再编辑",
            ApiError::AlreadyPublished => "作品已经发布过了",
            ApiError::RateLimited => "请求过于频繁",
            ApiError::InvalidFile(message) => message,
            ApiError::UnsupportedMediaType => "不支持的文件类型",
            ApiError::PayloadTooLarge => "文件过大",
            ApiError::PhoneExists => "该手机号已注册",
            ApiError::AccountNotFound => "账号不存在，请先注册",
            ApiError::NotCommunityMember => "你不是该社区成员",
            ApiError::OwnerCannotLeave => "社区所有者不能直接退出，需先转让",
            ApiError::HomeCommunityLocked => "至少需要保留一个已加入的社区",
            ApiError::CommunityNameTaken => "社区名称已被占用",
            ApiError::CommunityLimitReached => "创建的社区数量已达上限",
            ApiError::PinLimitReached => "置顶作品数量已达上限",
            ApiError::CommunityBanned => "你已被该社区封禁",
            ApiError::CommunityMuted => "你已被该社区禁言，暂时无法发言",
            ApiError::CommunityArchived => "社区已归档，当前为只读状态",
            ApiError::AlreadyReported => "你已经举报过这条评论了",
            ApiError::AlreadyResolved => "该举报已经处理过了",
            ApiError::NotPublished => "作品当前不是已发布状态",
            ApiError::InvalidRequest | ApiError::Json(_) => "请求参数不合法",
            ApiError::Invalid(message) => message,
            ApiError::Db(_) | ApiError::Internal => "服务器内部错误",
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        // 内部错误只记日志，不把数据库细节返回给客户端。
        if let ApiError::Db(error) = &self {
            tracing::error!(error = %error, "database error");
        }
        let body = ErrorBody {
            code: self.code(),
            message: self.message(),
        };
        (self.status(), Json(body)).into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contract_error_codes_and_statuses() {
        assert_eq!(ApiError::Unauthorized.code(), "unauthorized");
        assert_eq!(ApiError::Unauthorized.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(ApiError::InvalidPhone.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            ApiError::LikeRequiresLogin.status(),
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(ApiError::LikeRequiresLogin.code(), "like_requires_login");
        assert_eq!(ApiError::CommentEmpty.code(), "comment_empty");
        assert_eq!(ApiError::CommentTooLong.code(), "comment_too_long");
        assert_eq!(ApiError::CommentTooLong.status(), StatusCode::BAD_REQUEST);
        assert_eq!(ApiError::Forbidden.status(), StatusCode::FORBIDDEN);
        assert_eq!(ApiError::NotFound.status(), StatusCode::NOT_FOUND);
        assert_eq!(ApiError::InvalidRequest.code(), "invalid_request");
        assert_eq!(
            ApiError::Db(sqlx::Error::RowNotFound).status(),
            StatusCode::INTERNAL_SERVER_ERROR
        );
        assert_eq!(ApiError::Db(sqlx::Error::RowNotFound).code(), "internal");
    }
}

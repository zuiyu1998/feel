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
    #[error("invalid_code")]
    InvalidCode,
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
    /// 其它参数校验失败：统一 `400 invalid_request`，message 说明具体原因。
    #[error("{0}")]
    Invalid(&'static str),
    /// 请求体无法解析等通用 400。
    #[error("invalid_request")]
    InvalidRequest,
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
            ApiError::InvalidPhone => "invalid_phone",
            ApiError::InvalidCode => "invalid_code",
            ApiError::NotFound => "not_found",
            ApiError::Forbidden => "forbidden",
            ApiError::InvalidRequest | ApiError::Json(_) | ApiError::Invalid(_) => {
                "invalid_request"
            }
            ApiError::Db(_) => "internal",
        }
    }

    pub fn status(&self) -> StatusCode {
        match self {
            ApiError::Unauthorized | ApiError::LikeRequiresLogin => StatusCode::UNAUTHORIZED,
            ApiError::Forbidden => StatusCode::FORBIDDEN,
            ApiError::NotFound => StatusCode::NOT_FOUND,
            ApiError::InvalidPhone
            | ApiError::InvalidCode
            | ApiError::InvalidRequest
            | ApiError::CommentEmpty
            | ApiError::CommentTooLong
            | ApiError::Invalid(_)
            | ApiError::Json(_) => StatusCode::BAD_REQUEST,
            ApiError::NicknameTaken | ApiError::NicknameLocked => StatusCode::CONFLICT,
            ApiError::Db(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    pub fn message(&self) -> &'static str {
        match self {
            ApiError::Unauthorized => "请先登录",
            ApiError::LikeRequiresLogin => "请先登录后再点赞",
            ApiError::CommentEmpty => "评论内容不能为空",
            ApiError::CommentTooLong => "评论最多 200 字",
            ApiError::InvalidPhone => "手机号格式不正确",
            ApiError::InvalidCode => "验证码不正确",
            ApiError::NotFound => "资源不存在",
            ApiError::Forbidden => "没有操作权限",
            ApiError::NicknameTaken => "昵称已被占用",
            ApiError::NicknameLocked => "昵称 30 天内只能修改一次",
            ApiError::InvalidRequest | ApiError::Json(_) => "请求参数不合法",
            ApiError::Invalid(message) => message,
            ApiError::Db(_) => "服务器内部错误",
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

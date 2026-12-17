//! HTTP 层：路由、状态、M1 的会话与登录登出端点。

use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::{
    ConnectInfo, DefaultBodyLimit, FromRequest, FromRequestParts, Path, Request, State,
};
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, patch, post, put};
use axum::{Json, Router};
use serde::de::DeserializeOwned;
use sqlx::PgPool;
use tower_http::trace::TraceLayer;

use crate::activity::handler as activity_handler;
use crate::auth::{self, AuthUser, MaybeUser};
use crate::badges::handler as badges_handler;
use crate::comments::handler as comments_handler;
use crate::communities::handler as communities_handler;
use crate::config::Config;
use crate::error::ApiError;
use crate::media::handler as media_handler;
use crate::reactions::handler as reactions_handler;
use crate::reports::handler as reports_handler;
use crate::users;
use crate::users::handler as users_handler;
use crate::works::handler as works_handler;

pub mod cursor;
pub mod dto;
pub mod rate_limit;
pub mod ts;

pub use dto::{
    ChangePasswordRequest, Health, LoginRequest, RegisterRequest, ResetPasswordRequest, Session,
};

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub pool: PgPool,
}

impl AppState {
    pub fn new(config: Config, pool: PgPool) -> Self {
        Self {
            config: Arc::new(config),
            pool,
        }
    }
}

pub fn router(state: AppState) -> Router {
    let api = Router::new()
        .route("/session", get(get_session))
        .route("/auth/register", post(register))
        .route("/auth/login", post(login))
        .route("/auth/password/reset", post(reset_password))
        .route("/auth/refresh", post(refresh))
        .route("/auth/logout", post(logout))
        .route(
            "/me",
            get(users_handler::get_me)
                .patch(users_handler::update_me)
                .delete(users_handler::delete_me),
        )
        .route("/me/password", patch(change_password))
        .route("/me/badges", get(users_handler::my_badges))
        .route("/badges/{grant_id}", get(badges_handler::get_badge_detail))
        .route("/users/{id}", get(reactions_handler::get_person))
        .route(
            "/users/{id}/reactions",
            post(reactions_handler::post_reaction),
        )
        .route("/me/works", get(works_handler::my_works))
        .route("/me/communities", get(communities_handler::my_communities))
        .route(
            "/me/community-badges",
            get(communities_handler::my_community_badges),
        )
        .route("/community/members", get(works_handler::community_members))
        .route("/community/works", get(works_handler::community_works))
        .route(
            "/community/works/recommended",
            get(works_handler::recommended_works),
        )
        .route(
            "/communities",
            get(communities_handler::list_communities).post(communities_handler::create_community),
        )
        .route(
            "/communities/{id}",
            get(communities_handler::get_community).patch(communities_handler::update_community),
        )
        .route(
            "/discover/communities",
            get(communities_handler::discover_communities),
        )
        .route(
            "/communities/{id}/leaderboard/members",
            get(communities_handler::member_leaderboard),
        )
        .route(
            "/communities/{id}/leaderboard/works",
            get(communities_handler::work_leaderboard),
        )
        .route(
            "/communities/{id}/badge-levels",
            get(communities_handler::list_badge_levels),
        )
        .route(
            "/communities/{id}/badge-levels/{level}",
            put(communities_handler::set_badge_level)
                .delete(communities_handler::reset_badge_level),
        )
        .route(
            "/communities/{id}/members/{userId}/badge",
            put(communities_handler::set_member_badge)
                .delete(communities_handler::remove_member_badge),
        )
        .route(
            "/communities/{id}/members/{userId}/xp",
            get(communities_handler::member_xp),
        )
        .route("/communities/{id}/stats", get(communities_handler::stats))
        .route(
            "/communities/{id}/archive",
            post(communities_handler::archive),
        )
        .route(
            "/communities/{id}/unarchive",
            post(communities_handler::unarchive),
        )
        .route(
            "/communities/{id}/owner",
            put(communities_handler::transfer_owner),
        )
        .route(
            "/communities/{id}/members/{userId}",
            delete(communities_handler::remove_member),
        )
        .route(
            "/communities/{id}/members/{userId}/mute",
            post(communities_handler::mute_member).delete(communities_handler::unmute_member),
        )
        .route(
            "/communities/{id}/bans",
            get(communities_handler::list_bans).post(communities_handler::ban_member),
        )
        .route(
            "/communities/{id}/bans/{userId}",
            delete(communities_handler::unban_member),
        )
        .route(
            "/communities/{id}/announcements",
            get(communities_handler::list_announcements)
                .post(communities_handler::create_announcement),
        )
        .route(
            "/communities/{id}/announcements/{announcementId}",
            patch(communities_handler::update_announcement)
                .delete(communities_handler::delete_announcement),
        )
        .route("/communities/{id}/pins", post(communities_handler::add_pin))
        .route(
            "/communities/{id}/pins/{workId}",
            delete(communities_handler::remove_pin),
        )
        .route(
            "/communities/{id}/members",
            get(communities_handler::list_members),
        )
        .route(
            "/communities/{id}/members/{userId}/role",
            patch(communities_handler::set_member_role),
        )
        .route(
            "/communities/{id}/join",
            post(communities_handler::join).delete(communities_handler::leave),
        )
        .route(
            "/communities/{id}/works",
            get(works_handler::community_works_by_id),
        )
        .route(
            "/communities/{id}/works/recommended",
            get(works_handler::community_recommended_by_id),
        )
        .route("/works", post(works_handler::create_work))
        .route("/works/import", post(works_handler::import_work))
        .route("/media", post(media_handler::upload))
        .route("/media/{id}", get(media_handler::get))
        .route(
            "/works/{id}",
            get(works_handler::get_work)
                .patch(works_handler::update_work)
                .delete(works_handler::delete_work),
        )
        .route("/works/{id}/publish", post(works_handler::publish_work))
        .route("/works/{id}/unpublish", post(works_handler::unpublish_work))
        .route("/works/{id}/answers", get(works_handler::question_answers))
        .route("/works/{id}/reports", post(works_handler::report_work))
        .route("/works/{id}/views", post(works_handler::record_view))
        .route("/works/{id}/save", put(works_handler::toggle_save))
        .route("/works/{id}/like", put(works_handler::toggle_like))
        .route(
            "/works/{id}/comments",
            get(comments_handler::list_comments).post(comments_handler::add_comment),
        )
        .route(
            "/comments/{id}",
            delete(comments_handler::delete_comment).patch(comments_handler::update_comment),
        )
        .route(
            "/comments/{id}/like",
            put(comments_handler::toggle_comment_like),
        )
        .route(
            "/comments/{id}/reports",
            post(comments_handler::report_comment),
        )
        .route("/moderation/reports", get(reports_handler::list_reports))
        .route(
            "/moderation/reports/{id}/resolve",
            post(reports_handler::resolve_report),
        )
        .route(
            "/moderation/users/{id}/role",
            patch(reports_handler::change_role),
        )
        .route("/moderation/users", get(users_handler::list_users))
        .route("/activity", get(activity_handler::feed));

    // `/dev/*` 双重开关：debug 构建或显式 `--features dev-api` 编译，且运行期开启。
    #[cfg(any(debug_assertions, feature = "dev-api"))]
    let api = if state.config.enable_dev_api {
        api.nest("/dev", crate::dev::routes())
    } else {
        api
    };

    let limiter = rate_limit::RateLimiter::new(state.config.rate_limit_per_minute);
    let limiter_for_layer = limiter.clone();

    Router::new()
        .route("/healthz", get(healthz))
        .nest("/api/v1", api)
        .layer(DefaultBodyLimit::disable())
        .layer(axum::middleware::map_response(with_json_charset))
        .layer(axum::middleware::from_fn(buffer_request_body))
        .layer(axum::middleware::from_fn(move |request, next| {
            let limiter = limiter_for_layer.clone();
            async move { rate_limit_request(limiter, request, next).await }
        }))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

/// 请求体上限（与 axum 默认 JSON 限制一致）。
const BODY_LIMIT_BYTES: usize = 8 * 1024 * 1024;

/// 按 token（优先）或来源 IP 做固定窗口限流；`/healthz` 不限。
async fn rate_limit_request(
    limiter: Arc<rate_limit::RateLimiter>,
    request: Request,
    next: Next,
) -> Response {
    if request.uri().path() == "/healthz" {
        return next.run(request).await;
    }

    let key = rate_limit_key(&request);
    if limiter.check(&key) {
        return next.run(request).await;
    }

    (
        StatusCode::TOO_MANY_REQUESTS,
        [(axum::http::header::RETRY_AFTER, "60")],
        Json(serde_json::json!({
            "code": "rate_limited",
            "message": "请求过于频繁",
        })),
    )
        .into_response()
}

fn rate_limit_key(request: &Request) -> String {
    if let Some(value) = request
        .headers()
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
    {
        let token = value
            .strip_prefix("Bearer ")
            .or_else(|| value.strip_prefix("bearer "))
            .unwrap_or(value);
        let hash = auth::hash_token(token);
        return format!("token:{:02x}{:02x}", hash[0], hash[1]);
    }
    if let Some(ConnectInfo(addr)) = request.extensions().get::<ConnectInfo<SocketAddr>>() {
        return format!("ip:{}", addr.ip());
    }
    "local".to_owned()
}

/// 先把请求体完整读入内存，再交给后续提取器。
///
/// 鉴权在 body 之前失败时，如果连接里还残留未读数据，服务端会直接关闭连接，
/// 客户端表现为连接被重置（Windows 上 WinError 10053）。统一读完可以避免。
async fn buffer_request_body(request: Request, next: axum::middleware::Next) -> Response {
    let (parts, body) = request.into_parts();
    match axum::body::to_bytes(body, BODY_LIMIT_BYTES).await {
        Ok(bytes) => {
            next.run(Request::from_parts(parts, axum::body::Body::from(bytes)))
                .await
        }
        Err(_) => (
            StatusCode::PAYLOAD_TOO_LARGE,
            Json(serde_json::json!({
                "code": "payload_too_large",
                "message": "请求体过大",
            })),
        )
            .into_response(),
    }
}

/// 契约 §1 通用约定：`application/json; charset=utf-8`；axum 默认不带 charset。
async fn with_json_charset(mut response: Response) -> Response {
    let is_json = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("application/json"));
    if is_json {
        response.headers_mut().insert(
            CONTENT_TYPE,
            HeaderValue::from_static("application/json; charset=utf-8"),
        );
    }
    response
}

/// 运维健康检查（不在契约内）：DB 不通返回 503。
async fn healthz(State(state): State<AppState>) -> (StatusCode, Json<Health>) {
    let db_up = sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(&state.pool)
        .await
        .is_ok();
    let health = Health {
        status: if db_up { "ok" } else { "degraded" },
        db: if db_up { "up" } else { "down" },
        version: env!("CARGO_PKG_VERSION"),
    };
    let status = if db_up {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (status, Json(health))
}

/// `GET /session`：游客可读，返回 `{ signedIn, user }`。
async fn get_session(MaybeUser(user): MaybeUser) -> Json<Session> {
    let permissions = user
        .as_ref()
        .map(|user| user.role.permissions().to_vec())
        .unwrap_or_default();
    Json(Session {
        signed_in: user.is_some(),
        user: user.map(Into::into),
        token: None,
        permissions,
    })
}

/// 路径/请求体里的标识：非空、不超过 200 字符、不含控制字符。
///
/// PostgreSQL 的 text 不接受 NUL（0x00），未校验会变成 500。
pub fn is_valid_id(value: &str) -> bool {
    !value.is_empty() && value.len() <= 200 && !value.chars().any(char::is_control)
}

/// 校验过的路径参数，替代 `Path<String>`。
pub struct PathId(pub String);

impl<S> FromRequestParts<S> for PathId
where
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let Path(value) = Path::<String>::from_request_parts(parts, state)
            .await
            .map_err(|_| ApiError::InvalidRequest)?;
        if !is_valid_id(&value) {
            return Err(ApiError::Invalid("标识不合法"));
        }
        Ok(PathId(value))
    }
}

/// 请求体解析失败也要返回契约错误体 `{ code, message }`（axum 默认是纯文本）。
///
/// 先完整读取 body 再解析：避免解析失败时连接里残留未读数据被直接关闭。
pub struct ApiJson<T>(pub T);

impl<S, T> FromRequest<S> for ApiJson<T>
where
    T: DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = ApiError;

    async fn from_request(request: Request, state: &S) -> Result<Self, Self::Rejection> {
        let bytes = axum::body::Bytes::from_request(request, state)
            .await
            .map_err(|_| ApiError::InvalidRequest)?;
        let value = serde_json::from_slice(&bytes).map_err(|_| ApiError::InvalidRequest)?;
        Ok(ApiJson(value))
    }
}

/// `POST /auth/login`：手机号 + 密码登录，成功返回会话与 Bearer token（契约 v4.8）。
async fn login(
    State(state): State<AppState>,
    ApiJson(request): ApiJson<LoginRequest>,
) -> Result<Json<Session>, ApiError> {
    let phone = auth::normalize_phone(&request.phone)?;

    let mut user = users::find_by_phone(&state.pool, &phone)
        .await?
        .ok_or(ApiError::AccountNotFound)?;

    let stored_hash = users::password_hash_for(&state.pool, &user.id).await?;
    let valid = stored_hash
        .as_deref()
        .is_some_and(|hash| auth::password::verify_password(&request.password, hash));
    if !valid {
        return Err(ApiError::InvalidCredentials);
    }
    if state
        .config
        .operator_phones
        .iter()
        .any(|value| value == &phone)
        && user.role != users::UserRole::Operator
    {
        user = users::promote_to_operator(&state.pool, &user.id).await?;
    }
    let token = auth::issue_token(&state.pool, &user.id, state.config.token_ttl_days).await?;

    let permissions = user.role.permissions().to_vec();
    Ok(Json(Session {
        signed_in: true,
        user: Some(user.into_dto()),
        token: Some(token),
        permissions,
    }))
}

/// `POST /auth/register`：手机号 + 昵称 + 密码注册，成功后自动登录（契约 v4.4 / v4.8）。
async fn register(
    State(state): State<AppState>,
    ApiJson(request): ApiJson<RegisterRequest>,
) -> Result<(StatusCode, Json<Session>), ApiError> {
    let phone = auth::normalize_phone(&request.phone)?;
    let password_hash = auth::password::hash_password(&request.password)?;
    let mut user = users::register(&state.pool, &phone, &request.nickname, &password_hash).await?;

    if state
        .config
        .operator_phones
        .iter()
        .any(|value| value == &phone)
        && user.role != users::UserRole::Operator
    {
        user = users::promote_to_operator(&state.pool, &user.id).await?;
    }

    let token = auth::issue_token(&state.pool, &user.id, state.config.token_ttl_days).await?;
    let permissions = user.role.permissions().to_vec();
    Ok((
        StatusCode::CREATED,
        Json(Session {
            signed_in: true,
            user: Some(user.into_dto()),
            token: Some(token),
            permissions,
        }),
    ))
}

/// `PATCH /me/password`：修改当前账号密码（契约 v4.9）。
/// 校验当前密码；成功后保留当前 token、撤销其他会话。
async fn change_password(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    headers: HeaderMap,
    ApiJson(request): ApiJson<ChangePasswordRequest>,
) -> Result<StatusCode, ApiError> {
    let stored = users::password_hash_for(&state.pool, &user.id).await?;
    let current_valid = stored
        .as_deref()
        .is_some_and(|hash| auth::password::verify_password(&request.current_password, hash));
    if !current_valid {
        return Err(ApiError::InvalidCurrentPassword);
    }

    let new_hash = auth::password::hash_password(&request.new_password)?;
    let keep = auth::bearer_from_headers(&headers).map(|token| auth::hash_token(&token));
    users::update_password(&state.pool, &user.id, &new_hash, keep.as_deref()).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /auth/password/reset`：忘记密码重置（契约 v4.9）。
/// 校验手机号对应账号与短信验证码；成功后撤销该账号全部会话。
async fn reset_password(
    State(state): State<AppState>,
    ApiJson(request): ApiJson<ResetPasswordRequest>,
) -> Result<StatusCode, ApiError> {
    let phone = auth::normalize_phone(&request.phone)?;
    let user = users::find_by_phone(&state.pool, &phone)
        .await?
        .ok_or(ApiError::AccountNotFound)?;
    if request.code.trim() != state.config.sms_mock_code {
        return Err(ApiError::InvalidCode);
    }

    let new_hash = auth::password::hash_password(&request.new_password)?;
    users::update_password(&state.pool, &user.id, &new_hash, None).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /auth/refresh`：轮换 token（旧 token 立即失效，契约 v4.1）。
async fn refresh(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Session>, ApiError> {
    let token = auth::bearer_from_headers(&headers).ok_or(ApiError::Unauthorized)?;
    let Some((user, new_token)) =
        auth::rotate_token(&state.pool, &token, state.config.token_ttl_days).await?
    else {
        return Err(ApiError::Unauthorized);
    };

    let permissions = user.role.permissions().to_vec();
    Ok(Json(Session {
        signed_in: true,
        user: Some(user.into_dto()),
        token: Some(new_token),
        permissions,
    }))
}

/// `POST /auth/logout`：使当前 token 失效，返回 204。
async fn logout(
    State(state): State<AppState>,
    _user: AuthUser,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    let token = auth::bearer_from_headers(&headers).ok_or(ApiError::Unauthorized)?;
    sqlx::query("DELETE FROM session_tokens WHERE token_hash = $1")
        .bind(auth::hash_token(&token))
        .execute(&state.pool)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

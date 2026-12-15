//! 演示接口（仅开发包 / 内测）：模拟阅读、推进一天、重置种子、切换账号。
//!
//! 双重开关：编译期 `dev-api` 特性（debug 构建自动包含）+ 运行期 `ENABLE_DEV_API`。

use axum::Router;
use axum::routing::post;

use crate::api::AppState;
use crate::api::dto::Session;
use crate::error::ApiError;
use crate::jobs::badge_dispatch;
use crate::seed;
use crate::works;

pub mod handler;

/// `/dev/*` 子路由。
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/simulate-reads", post(handler::simulate_reads))
        .route("/advance-day", post(handler::advance_day))
        .route("/reset", post(handler::reset))
        .route("/switch-user", post(handler::switch_user))
}

/// 模拟阅读的单次上限：契约 v1.1 声明 `maximum: 100000`。
pub const MAX_SIMULATED_READS: i64 = 100_000;

/// 模拟阅读：直接累加去重阅读（不写 UV 明细），返回最新值。
pub async fn simulate_reads(
    pool: &sqlx::PgPool,
    article_id: &str,
    count: f64,
) -> Result<i64, ApiError> {
    if !crate::api::is_valid_id(article_id) {
        return Err(ApiError::Invalid("articleId 不合法"));
    }
    // JSON Schema 的 integer 允许 1.0 这类整值浮点，先校验再转换
    if count.fract() != 0.0 || !(1.0..=MAX_SIMULATED_READS as f64).contains(&count) {
        return Err(ApiError::Invalid("count 必须在 1–100000 之间"));
    }
    let count = count as i64;
    works::require_published(pool, article_id).await?;

    let unique_views = sqlx::query_scalar::<_, i64>(
        "UPDATE article_stats SET unique_views = unique_views + $2 \
         WHERE article_id = $1 RETURNING unique_views",
    )
    .bind(article_id)
    .bind(count)
    .fetch_optional(pool)
    .await?
    .ok_or(ApiError::NotFound)?;

    Ok(unique_views)
}

/// 推进一天：复用真实派发逻辑。
pub async fn advance_day(pool: &sqlx::PgPool) -> Result<i64, ApiError> {
    Ok(badge_dispatch::dispatch(pool).await?.granted)
}

/// 重置：清空业务数据并重灌固定种子。
pub async fn reset(pool: &sqlx::PgPool) -> Result<(), ApiError> {
    seed::reset(pool).await?;
    seed::demo_dataset(pool).await?;
    Ok(())
}

/// 切换账号：为目标用户签发 token，便于前端联调。
pub async fn switch_user(pool: &sqlx::PgPool, user_id: &str) -> Result<Session, ApiError> {
    if !crate::api::is_valid_id(user_id) {
        return Err(ApiError::Invalid("userId 不合法"));
    }
    let user = crate::users::find_by_id(pool, user_id)
        .await?
        .ok_or(ApiError::NotFound)?;
    let token =
        crate::auth::issue_token(pool, &user.id, crate::auth::DEFAULT_TOKEN_TTL_DAYS).await?;
    let permissions = user.role.permissions().to_vec();
    Ok(Session {
        signed_in: true,
        user: Some(user.into_dto()),
        token: Some(token),
        permissions,
    })
}

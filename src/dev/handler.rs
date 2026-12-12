//! `/dev/*` HTTP handler（仅开发包，需登录；契约 v1.2）。

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;

use crate::api::ApiJson;
use crate::api::AppState;
use crate::api::dto::{
    GrantedResult, Session, SimulateReadsRequest, SimulateReadsResult, SwitchUserRequest,
};
use crate::auth::AuthUser;
use crate::dev;
use crate::error::ApiError;

/// `POST /dev/simulate-reads`
pub async fn simulate_reads(
    State(state): State<AppState>,
    _user: AuthUser,
    ApiJson(request): ApiJson<SimulateReadsRequest>,
) -> Result<Json<SimulateReadsResult>, ApiError> {
    let unique_views = dev::simulate_reads(&state.pool, &request.article_id, request.count).await?;
    Ok(Json(SimulateReadsResult { unique_views }))
}

/// `POST /dev/advance-day`
pub async fn advance_day(
    State(state): State<AppState>,
    _user: AuthUser,
) -> Result<Json<GrantedResult>, ApiError> {
    let granted = dev::advance_day(&state.pool).await?;
    Ok(Json(GrantedResult { granted }))
}

/// `POST /dev/reset`
pub async fn reset(State(state): State<AppState>, _user: AuthUser) -> Result<StatusCode, ApiError> {
    dev::reset(&state.pool).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /dev/switch-user`
pub async fn switch_user(
    State(state): State<AppState>,
    _user: AuthUser,
    ApiJson(request): ApiJson<SwitchUserRequest>,
) -> Result<Json<Session>, ApiError> {
    Ok(Json(dev::switch_user(&state.pool, &request.user_id).await?))
}

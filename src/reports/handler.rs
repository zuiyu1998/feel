//! 运营（举报审核与角色管理）HTTP handler：基于用户角色鉴权（契约 v4.0）。

use axum::Json;
use axum::extract::{RawQuery, State};

use crate::api::ApiJson;
use crate::api::AppState;
use crate::api::PathId;
use crate::api::cursor::{page_from_pairs, parse_query, query_value};
use crate::api::dto::{ChangeRoleRequest, Report, ReportStatus, ResolveReportRequest, User};
use crate::auth::{Moderator, Operator};
use crate::error::ApiError;
use crate::reports;
use crate::users::{self, UserRole};

/// `GET /moderation/reports?status=&limit=&cursor=`
pub async fn list_reports(
    State(state): State<AppState>,
    Moderator(_user): Moderator,
    RawQuery(raw): RawQuery,
) -> Result<Json<Vec<Report>>, ApiError> {
    let pairs = parse_query(raw.as_deref());
    let status = match query_value(&pairs, "status") {
        Some(Some(value)) if !value.is_empty() => match value.as_str() {
            "pending" => ReportStatus::Pending,
            "resolved" => ReportStatus::Resolved,
            "dismissed" => ReportStatus::Dismissed,
            _ => {
                return Err(ApiError::Invalid(
                    "status 只能是 pending / resolved / dismissed",
                ));
            }
        },
        _ => ReportStatus::Pending,
    };

    let query = page_from_pairs(&pairs)?;
    let limit = query.limit(Some(50))?;
    let before = match query.cursor_id() {
        Some(id) => match reports::cursor_time(&state.pool, id).await? {
            Some(at) => Some((at, id.to_owned())),
            None => return Ok(Json(Vec::new())),
        },
        None => None,
    };

    let rows = reports::list(
        &state.pool,
        status,
        limit,
        before.as_ref().map(|(at, id)| (at, id.as_str())),
    )
    .await?;
    Ok(Json(rows.into_iter().map(Report::from).collect()))
}

/// `POST /moderation/reports/{id}/resolve`
pub async fn resolve_report(
    State(state): State<AppState>,
    Moderator(_user): Moderator,
    PathId(id): PathId,
    ApiJson(request): ApiJson<ResolveReportRequest>,
) -> Result<Json<Report>, ApiError> {
    let report =
        reports::resolve(&state.pool, &id, &request.decision, request.note.as_deref()).await?;
    Ok(Json(report))
}

/// `PATCH /moderation/users/{id}/role`（仅 operator）
pub async fn change_role(
    State(state): State<AppState>,
    Operator(operator): Operator,
    PathId(id): PathId,
    ApiJson(request): ApiJson<ChangeRoleRequest>,
) -> Result<Json<User>, ApiError> {
    if id == operator.id {
        return Err(ApiError::Invalid("不能修改自己的角色"));
    }
    let role = UserRole::parse(&request.role).ok_or(ApiError::Invalid(
        "role 只能是 member / moderator / operator",
    ))?;

    let user = users::set_role(&state.pool, &id, role)
        .await?
        .ok_or(ApiError::NotFound)?;
    Ok(Json(user.into_dto()))
}

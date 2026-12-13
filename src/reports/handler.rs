//! 运营（举报审核）HTTP handler：使用 `X-Moderator-Token` 鉴权（契约 v3.0）。

use axum::Json;
use axum::extract::{FromRequestParts, RawQuery, State};
use axum::http::request::Parts;

use crate::api::ApiJson;
use crate::api::AppState;
use crate::api::PathId;
use crate::api::cursor::{page_from_pairs, parse_query, query_value};
use crate::api::dto::{Report, ReportStatus, ResolveReportRequest};
use crate::error::ApiError;
use crate::reports;

/// 运营身份：校验 `X-Moderator-Token`。
///
/// - 服务端未配置 `MODERATOR_TOKEN`：接口整体不可用（403）；
/// - 请求头缺失或不匹配：401。
pub struct Moderator;

impl FromRequestParts<AppState> for Moderator {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let Some(expected) = state.config.moderator_token.as_deref() else {
            return Err(ApiError::Forbidden);
        };
        let provided = parts
            .headers
            .get("x-moderator-token")
            .and_then(|value| value.to_str().ok());
        match provided {
            Some(value) if value == expected => Ok(Moderator),
            _ => Err(ApiError::Unauthorized),
        }
    }
}

/// `GET /moderation/reports?status=&limit=&cursor=`
pub async fn list_reports(
    State(state): State<AppState>,
    _moderator: Moderator,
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
    _moderator: Moderator,
    PathId(id): PathId,
    ApiJson(request): ApiJson<ResolveReportRequest>,
) -> Result<Json<Report>, ApiError> {
    let report =
        reports::resolve(&state.pool, &id, &request.decision, request.note.as_deref()).await?;
    Ok(Json(report))
}

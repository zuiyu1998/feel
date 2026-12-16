//! 作品相关的 HTTP handler（M2：社区列表、推荐、详情、UV、收藏、点赞）。

use axum::Json;
use axum::extract::{Multipart, RawQuery, State};
use axum::http::StatusCode;

use crate::api::ApiJson;
use crate::api::cursor::{PageQuery, page_from_pairs, parse_query, query_value};
use crate::api::dto::{
    CommunityMember, CreateReportRequest, CreateWorkRequest, LikeState, MyWorksQuery, Report,
    SaveState, UpdateWorkRequest, ViewCounted, Work, WorkSummary, WorkView,
};
use crate::api::{AppState, PathId};
use crate::auth::{AuthUser, MaybeUser};
use crate::communities::{self, MemberFilter};
use crate::error::ApiError;
use crate::reports;
use crate::works::{self, DraftInput, DraftPatch, MyWorksStatus};

fn validate_community_id(value: &str) -> Result<String, ApiError> {
    if crate::api::is_valid_id(value) {
        Ok(value.to_owned())
    } else {
        Err(ApiError::Invalid("communityId 不合法"))
    }
}

/// `POST /works`：创建草稿（契约 v1.2）。
pub async fn create_work(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    ApiJson(request): ApiJson<CreateWorkRequest>,
) -> Result<(StatusCode, Json<Work>), ApiError> {
    let community_id = match request.community_id.as_deref() {
        Some(value) => validate_community_id(value)?,
        None => user.community_id.clone(),
    };
    let work = works::create_draft(
        &state.pool,
        &user.id,
        DraftInput {
            title: request.title,
            body: request.body,
            kind: request.kind,
            cover_color: request.cover_color,
            cover_url: request.cover_url,
            duration_seconds: request.duration_seconds,
            question_id: request.question_id,
            community_id,
        },
    )
    .await?;
    Ok((StatusCode::CREATED, Json(work.into())))
}

/// `PATCH /works/{id}`：编辑自己的草稿（契约 v1.2）。
pub async fn update_work(
    State(state): State<AppState>,
    PathId(id): PathId,
    AuthUser(user): AuthUser,
    ApiJson(request): ApiJson<UpdateWorkRequest>,
) -> Result<Json<Work>, ApiError> {
    let patch = DraftPatch {
        title: request.title,
        body: request.body,
        cover_color: request.cover_color,
        cover_url: request.cover_url,
        duration_seconds: request.duration_seconds,
    };
    let work = works::update_draft(&state.pool, &id, &user.id, patch).await?;
    Ok(Json(work.into()))
}

/// `POST /works/import`：上传 Markdown / 纯文本生成草稿（契约 v4.3）。
pub async fn import_work(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    mut multipart: Multipart,
) -> Result<(StatusCode, Json<Work>), ApiError> {
    const IMPORT_MAX_BYTES: usize = 256 * 1024;

    let mut text: Option<axum::body::Bytes> = None;
    let mut cover: Option<(Option<String>, axum::body::Bytes)> = None;
    let mut cover_color: Option<String> = None;
    let mut community_id: Option<String> = None;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|_| ApiError::InvalidFile("表单解析失败"))?
    {
        match field.name() {
            Some("file") => {
                text = Some(
                    field
                        .bytes()
                        .await
                        .map_err(|_| ApiError::InvalidFile("文件读取失败"))?,
                );
            }
            Some("cover") => {
                let mime = field.content_type().map(str::to_owned);
                let bytes = field
                    .bytes()
                    .await
                    .map_err(|_| ApiError::InvalidFile("封面读取失败"))?;
                cover = Some((mime, bytes));
            }
            Some("coverColor") => {
                cover_color = Some(
                    field
                        .text()
                        .await
                        .map_err(|_| ApiError::InvalidFile("coverColor 读取失败"))?,
                );
            }
            Some("communityId") => {
                community_id = Some(
                    field
                        .text()
                        .await
                        .map_err(|_| ApiError::InvalidFile("communityId 读取失败"))?,
                );
            }
            _ => {}
        }
    }

    let Some(bytes) = text else {
        return Err(ApiError::InvalidFile("缺少 file 字段"));
    };
    if bytes.len() > IMPORT_MAX_BYTES {
        return Err(ApiError::PayloadTooLarge);
    }
    // 客户端声明的 MIME 不可靠（.md 常被传成 application/octet-stream），
    // 这里只校验大小与 UTF-8，内容是否可读由正文解析决定。
    let content = String::from_utf8(bytes.to_vec())
        .map_err(|_| ApiError::InvalidFile("文件必须是 UTF-8 编码"))?;
    let community_id = match community_id.as_deref().map(str::trim) {
        Some(value) if !value.is_empty() => validate_community_id(value)?,
        _ => user.community_id.clone(),
    };

    let cover_url = match cover {
        Some((declared, cover_bytes)) => {
            if cover_bytes.len() as u64 > state.config.media_max_bytes {
                return Err(ApiError::PayloadTooLarge);
            }
            let media = crate::media::save_image(
                &state.pool,
                &state.config.media_dir,
                &user.id,
                &cover_bytes,
                declared.as_deref(),
            )
            .await?;
            Some(media.url)
        }
        None => None,
    };

    // coverColor 契约只约束 1–32 字符：控制字符替换为空格，空白回退默认色，避免 schema-valid 请求被拒
    let cover_color = cover_color
        .map(|value| {
            let sanitized: String = value
                .chars()
                .map(|character| {
                    if character.is_control() {
                        ' '
                    } else {
                        character
                    }
                })
                .collect();
            let trimmed = sanitized.trim();
            if trimmed.is_empty() {
                "#E5E7EB".to_owned()
            } else {
                trimmed.to_owned()
            }
        })
        .unwrap_or_else(|| "#E5E7EB".to_owned());
    let work = works::import_markdown(
        &state.pool,
        &user.id,
        &content,
        &cover_color,
        cover_url.as_deref(),
        &community_id,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(work.into())))
}

/// `POST /works/{id}/unpublish`：下架自己的作品（契约 v3.0）。
pub async fn unpublish_work(
    State(state): State<AppState>,
    PathId(id): PathId,
    AuthUser(user): AuthUser,
) -> Result<Json<Work>, ApiError> {
    let work = works::unpublish(&state.pool, &id, &user.id).await?;
    Ok(Json(work.into()))
}

/// `POST /works/{id}/reports`：举报作品（契约 v4.0）。
pub async fn report_work(
    State(state): State<AppState>,
    PathId(id): PathId,
    AuthUser(user): AuthUser,
    ApiJson(request): ApiJson<CreateReportRequest>,
) -> Result<(StatusCode, Json<Report>), ApiError> {
    let report = reports::create_work_report(&state.pool, &user.id, &id, &request.reason).await?;
    Ok((StatusCode::CREATED, Json(report)))
}

/// `DELETE /works/{id}`：软删除自己的作品（契约 v3.0）。
pub async fn delete_work(
    State(state): State<AppState>,
    PathId(id): PathId,
    AuthUser(user): AuthUser,
) -> Result<StatusCode, ApiError> {
    works::delete(&state.pool, &id, &user.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /works/{id}/publish`：发布自己的草稿（契约 v1.2）。
pub async fn publish_work(
    State(state): State<AppState>,
    PathId(id): PathId,
    AuthUser(user): AuthUser,
) -> Result<Json<Work>, ApiError> {
    let work = works::publish(&state.pool, &id, &user.id).await?;
    Ok(Json(work.into()))
}

fn primary_community(user: &Option<crate::users::UserRow>) -> String {
    user.as_ref()
        .map(|user| user.community_id.clone())
        .unwrap_or_else(|| crate::users::DEFAULT_COMMUNITY_ID.to_owned())
}

/// `GET /community/members`（兼容别名，deprecated）：等价于主社区成员列表（排除自己）。
pub async fn community_members(
    State(state): State<AppState>,
    MaybeUser(user): MaybeUser,
) -> Result<Json<Vec<CommunityMember>>, ApiError> {
    let community_id = primary_community(&user);
    communities::ensure_exists(&state.pool, &community_id).await?;
    let viewer = user.as_ref().map(|user| user.id.as_str());
    let members = communities::list_members(
        &state.pool,
        &community_id,
        MemberFilter {
            role: None,
            q: None,
            limit: communities::MEMBERS_LIMIT,
            before: None,
            exclude_user: viewer,
        },
    )
    .await?;
    Ok(Json(
        members.into_iter().map(CommunityMember::from).collect(),
    ))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WorksFeed {
    Latest,
    Pinned,
    Featured,
}

async fn list_community_works(
    state: &AppState,
    community_id: &str,
    kind: Option<works::WorkKind>,
    query: Option<&str>,
    feed: WorksFeed,
    page: &PageQuery,
) -> Result<Json<Vec<WorkSummary>>, ApiError> {
    communities::ensure_exists(&state.pool, community_id).await?;
    let limit = page.limit(Some(works::COMMUNITY_LIMIT))?;
    let rows = match feed {
        WorksFeed::Latest => {
            let before = match page.cursor_id() {
                Some(id) => match works::cursor_time_published(&state.pool, id).await? {
                    Some(at) => Some((at, id.to_owned())),
                    None => return Ok(Json(Vec::new())),
                },
                None => None,
            };
            works::published_works(
                &state.pool,
                community_id,
                kind,
                query,
                limit,
                before.as_ref().map(|(at, id)| (at, id.as_str())),
            )
            .await?
        }
        WorksFeed::Pinned | WorksFeed::Featured => {
            let pin_kind = if feed == WorksFeed::Pinned {
                communities::PinKind::Pin
            } else {
                communities::PinKind::Feature
            };
            let before = match page.cursor_id() {
                Some(id) => {
                    match communities::pin_cursor_time(&state.pool, community_id, id, pin_kind)
                        .await?
                    {
                        Some(at) => Some((at, id.to_owned())),
                        None => return Ok(Json(Vec::new())),
                    }
                }
                None => None,
            };
            works::pinned_works(
                &state.pool,
                community_id,
                pin_kind,
                kind,
                query,
                limit,
                before.as_ref().map(|(at, id)| (at, id.as_str())),
            )
            .await?
        }
    };
    Ok(Json(rows.into_iter().map(WorkSummary::from).collect()))
}

/// `GET /community/works`（兼容别名，deprecated）：主社区（游客为默认社区）已发布作品。
pub async fn community_works(
    State(state): State<AppState>,
    MaybeUser(user): MaybeUser,
    query: PageQuery,
) -> Result<Json<Vec<WorkSummary>>, ApiError> {
    let community_id = primary_community(&user);
    list_community_works(&state, &community_id, None, None, WorksFeed::Latest, &query).await
}

/// `GET /communities/{id}/works?kind=&limit=&cursor=`：社区已发布作品（契约 v5.0）。
pub async fn community_works_by_id(
    State(state): State<AppState>,
    PathId(id): PathId,
    RawQuery(raw): RawQuery,
) -> Result<Json<Vec<WorkSummary>>, ApiError> {
    let pairs = parse_query(raw.as_deref());
    let kind = match query_value(&pairs, "kind") {
        Some(Some(value)) if !value.is_empty() => Some(works::WorkKind::parse(&value).ok_or(
            ApiError::Invalid("kind 只能是 article / video / question / answer"),
        )?),
        _ => None,
    };
    let feed = match query_value(&pairs, "feed") {
        Some(Some(value)) if !value.is_empty() => match value.as_str() {
            "latest" => WorksFeed::Latest,
            "pinned" => WorksFeed::Pinned,
            "featured" => WorksFeed::Featured,
            _ => return Err(ApiError::Invalid("feed 只能是 latest / pinned / featured")),
        },
        _ => WorksFeed::Latest,
    };
    let q = match query_value(&pairs, "q") {
        Some(Some(value)) => {
            if value.chars().count() > 50 {
                return Err(ApiError::Invalid("q 最多 50 个字符"));
            }
            if value.chars().any(char::is_control) {
                None
            } else {
                let value = value.trim();
                if value.is_empty() {
                    None
                } else {
                    Some(value.to_owned())
                }
            }
        }
        _ => None,
    };
    let page = page_from_pairs(&pairs)?;
    list_community_works(&state, &id, kind, q.as_deref(), feed, &page).await
}

/// `GET /works/{id}/answers`：问题的已发布回答（keyset 分页，契约 v4.7）。
pub async fn question_answers(
    State(state): State<AppState>,
    PathId(id): PathId,
    query: PageQuery,
) -> Result<Json<Vec<WorkSummary>>, ApiError> {
    let question = works::find_work(&state.pool, &id)
        .await?
        .ok_or(ApiError::NotFound)?;
    if question.kind != works::WorkKind::Question {
        return Err(ApiError::NotFound);
    }

    let limit = query.limit(Some(works::COMMUNITY_LIMIT))?;
    let before = match query.cursor_id() {
        Some(cursor) => match works::cursor_time_published(&state.pool, cursor).await? {
            Some(at) => Some((at, cursor.to_owned())),
            None => return Ok(Json(Vec::new())),
        },
        None => None,
    };
    let answers = works::question_answers(
        &state.pool,
        &id,
        limit,
        before.as_ref().map(|(at, id)| (at, id.as_str())),
    )
    .await?;
    Ok(Json(answers.into_iter().map(WorkSummary::from).collect()))
}

async fn list_community_recommended(
    state: &AppState,
    community_id: &str,
    page: &PageQuery,
) -> Result<Json<Vec<WorkSummary>>, ApiError> {
    communities::ensure_exists(&state.pool, community_id).await?;
    let limit = page
        .limit(Some(works::RECOMMENDED_LIMIT))?
        .unwrap_or(works::RECOMMENDED_LIMIT);
    let works = works::recommended_works(&state.pool, community_id, limit).await?;
    Ok(Json(works.into_iter().map(WorkSummary::from).collect()))
}

/// `GET /community/works/recommended`（兼容别名，deprecated）：主社区推荐。
pub async fn recommended_works(
    State(state): State<AppState>,
    MaybeUser(user): MaybeUser,
) -> Result<Json<Vec<WorkSummary>>, ApiError> {
    let community_id = primary_community(&user);
    let page = PageQuery::default();
    list_community_recommended(&state, &community_id, &page).await
}

/// `GET /communities/{id}/works/recommended?limit=`：社区推荐（契约 v5.0）。
pub async fn community_recommended_by_id(
    State(state): State<AppState>,
    PathId(id): PathId,
    page: PageQuery,
) -> Result<Json<Vec<WorkSummary>>, ApiError> {
    list_community_recommended(&state, &id, &page).await
}

/// `GET /me/works`：我的作品，支持 status 过滤与 keyset 分页（契约 v1.3）。
pub async fn my_works(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    query: MyWorksQuery,
) -> Result<Json<Vec<WorkSummary>>, ApiError> {
    let status = match query.status.as_deref() {
        None => MyWorksStatus::Published,
        Some(value) => MyWorksStatus::parse(value)
            .ok_or(ApiError::Invalid("status 只能是 published / draft / all"))?,
    };
    let limit = query.page.limit(Some(works::MY_WORKS_LIMIT))?;
    let before = match query.page.cursor_id() {
        Some(id) => match works::cursor_time_mine(&state.pool, id, &user.id, status).await? {
            Some(at) => Some((at, id.to_owned())),
            None => return Ok(Json(Vec::new())),
        },
        None => None,
    };
    let works = works::my_works(
        &state.pool,
        &user.id,
        status,
        limit,
        before.as_ref().map(|(at, id)| (at, id.as_str())),
    )
    .await?;
    Ok(Json(works.into_iter().map(WorkSummary::from).collect()))
}

/// `GET /works/{id}`：详情；草稿对非作者按 404 处理（A-03）。
pub async fn get_work(
    State(state): State<AppState>,
    PathId(id): PathId,
    MaybeUser(user): MaybeUser,
) -> Result<Json<WorkView>, ApiError> {
    let viewer = user.as_ref().map(|user| user.id.as_str());
    match works::work_view(&state.pool, &id, viewer).await? {
        Some(view) => Ok(Json(view)),
        None => Err(ApiError::NotFound),
    }
}

/// `POST /works/{id}/views`：总阅读 +1，UV 同账号同天只计一次。
///
/// 游客也可以上报（A-04）：计入总阅读，但 `counted = false`。
pub async fn record_view(
    State(state): State<AppState>,
    PathId(id): PathId,
    MaybeUser(user): MaybeUser,
) -> Result<Json<ViewCounted>, ApiError> {
    works::require_published(&state.pool, &id).await?;
    let viewer = user.as_ref().map(|user| user.id.as_str());
    let counted =
        works::record_view(&state.pool, &id, viewer, state.config.uv_day_offset_minutes).await?;
    Ok(Json(ViewCounted { counted }))
}

/// `PUT /works/{id}/save`：幂等切换，需登录。
pub async fn toggle_save(
    State(state): State<AppState>,
    PathId(id): PathId,
    AuthUser(user): AuthUser,
) -> Result<Json<SaveState>, ApiError> {
    works::require_published(&state.pool, &id).await?;
    let saved = works::toggle_save(&state.pool, &id, &user.id).await?;
    Ok(Json(SaveState { saved }))
}

/// `PUT /works/{id}/like`：幂等切换，游客返回 401 `like_requires_login`。
pub async fn toggle_like(
    State(state): State<AppState>,
    PathId(id): PathId,
    MaybeUser(user): MaybeUser,
) -> Result<Json<LikeState>, ApiError> {
    let Some(user) = user else {
        return Err(ApiError::LikeRequiresLogin);
    };
    works::require_published(&state.pool, &id).await?;
    let liked = works::toggle_like(&state.pool, &id, &user.id).await?;
    Ok(Json(LikeState { liked }))
}

//! 媒体 HTTP handler：`POST /media` 上传、`GET /media/{id}` 公开读取（契约 v4.3）。

use axum::Json;
use axum::extract::{Multipart, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};

use crate::api::dto::Media;
use crate::api::{AppState, PathId};
use crate::auth::AuthUser;
use crate::error::ApiError;
use crate::media;

/// `POST /media`：上传图片（png / jpeg / webp / gif）。
pub async fn upload(
    State(state): State<AppState>,
    AuthUser(user): AuthUser,
    mut multipart: Multipart,
) -> Result<(StatusCode, Json<Media>), ApiError> {
    let mut found: Option<(Option<String>, axum::body::Bytes)> = None;
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|_| ApiError::InvalidFile("表单解析失败"))?
    {
        if field.name() == Some("file") {
            let declared = field.content_type().map(str::to_owned);
            let bytes = field
                .bytes()
                .await
                .map_err(|_| ApiError::InvalidFile("文件读取失败"))?;
            found = Some((declared, bytes));
            break;
        }
    }

    let Some((declared, bytes)) = found else {
        return Err(ApiError::InvalidFile("缺少 file 字段"));
    };
    if bytes.len() as u64 > state.config.media_max_bytes {
        return Err(ApiError::PayloadTooLarge);
    }

    let media = media::save_image(
        &state.pool,
        &state.config.media_dir,
        &user.id,
        &bytes,
        declared.as_deref(),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(media)))
}

/// `GET /media/{id}`：公开读取，可长期缓存。
pub async fn get(State(state): State<AppState>, PathId(id): PathId) -> Result<Response, ApiError> {
    // 只允许生成的 id 形态，避免任何路径穿越
    if !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(ApiError::NotFound);
    }

    let Some(media) = media::load(&state.pool, &state.config.media_dir, &id).await? else {
        return Err(ApiError::NotFound);
    };

    let content_type = HeaderValue::from_str(&media.mime).map_err(|_| ApiError::NotFound)?;
    Ok((
        [
            (header::CONTENT_TYPE, content_type),
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=31536000, immutable"),
            ),
        ],
        media.bytes,
    )
        .into_response())
}

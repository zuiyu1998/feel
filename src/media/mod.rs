//! 媒体：图片上传、存储与读取（契约 v4.3）。

use std::path::Path;

use sqlx::{FromRow, PgPool};

use crate::api::dto::Media;
use crate::error::ApiError;

pub mod handler;

#[derive(Debug, Clone, FromRow)]
pub struct MediaRow {
    pub id: String,
    pub owner_id: String,
    pub file_name: String,
    pub mime: String,
    pub size_bytes: i64,
}

impl From<MediaRow> for Media {
    fn from(row: MediaRow) -> Self {
        Self {
            url: format!("/media/{}", row.id),
            id: row.id,
            mime: row.mime,
            size: row.size_bytes,
        }
    }
}

pub struct LoadedMedia {
    pub mime: String,
    pub bytes: Vec<u8>,
}

/// 根据文件头判断图片类型（不信任客户端声明的 Content-Type）。
pub fn sniff_image_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(b"\xFF\xD8\xFF") {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// 保存图片：写文件 + 写 `media` 行；数据库失败时回滚文件。
pub async fn save_image(
    pool: &PgPool,
    dir: &Path,
    owner_id: &str,
    bytes: &[u8],
    declared_mime: Option<&str>,
) -> Result<Media, ApiError> {
    if bytes.is_empty() {
        return Err(ApiError::InvalidFile("文件为空"));
    }
    let mime = sniff_image_mime(bytes).ok_or(ApiError::UnsupportedMediaType)?;
    if let Some(declared) = declared_mime
        && declared != mime
    {
        return Err(ApiError::UnsupportedMediaType);
    }

    let id = format!("m_{}", uuid::Uuid::new_v4().simple());
    tokio::fs::create_dir_all(dir).await.map_err(|error| {
        tracing::error!(%error, dir = %dir.display(), "创建媒体目录失败");
        sqlx::Error::Io(error)
    })?;
    let path = dir.join(&id);
    tokio::fs::write(&path, bytes).await.map_err(|error| {
        tracing::error!(%error, path = %path.display(), "写入媒体文件失败");
        sqlx::Error::Io(error)
    })?;

    let size = bytes.len() as i64;
    let result = sqlx::query(
        "INSERT INTO media (id, owner_id, file_name, mime, size_bytes) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(&id)
    .bind(owner_id)
    .bind(&id)
    .bind(mime)
    .bind(size)
    .execute(pool)
    .await;

    if let Err(error) = result {
        let _ = tokio::fs::remove_file(&path).await;
        return Err(ApiError::Db(error));
    }

    let row = sqlx::query_as::<_, MediaRow>("SELECT * FROM media WHERE id = $1")
        .bind(&id)
        .fetch_one(pool)
        .await?;
    Ok(row.into())
}

/// 读取图片；不存在（含文件被删）返回 `None`。
pub async fn load(pool: &PgPool, dir: &Path, id: &str) -> Result<Option<LoadedMedia>, sqlx::Error> {
    let row =
        sqlx::query_as::<_, (String, String)>("SELECT mime, file_name FROM media WHERE id = $1")
            .bind(id)
            .fetch_optional(pool)
            .await?;

    let Some((mime, file_name)) = row else {
        return Ok(None);
    };

    match tokio::fs::read(dir.join(&file_name)).await {
        Ok(bytes) => Ok(Some(LoadedMedia { mime, bytes })),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(sqlx::Error::Io(error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniffs_supported_images() {
        assert_eq!(
            sniff_image_mime(b"\x89PNG\r\n\x1a\n    "),
            Some("image/png")
        );
        assert_eq!(sniff_image_mime(b"\xFF\xD8\xFF\xE0"), Some("image/jpeg"));
        assert_eq!(sniff_image_mime(b"GIF89a...."), Some("image/gif"));
        assert_eq!(
            sniff_image_mime(b"RIFF\0\0\0\0WEBPVP8 "),
            Some("image/webp")
        );
    }

    #[test]
    fn rejects_unknown_and_empty() {
        assert_eq!(sniff_image_mime(b""), None);
        assert_eq!(sniff_image_mime(b"%PDF-1.7"), None);
        assert_eq!(sniff_image_mime(b"<html>"), None);
    }
}

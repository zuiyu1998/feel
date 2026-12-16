//! 文章上传集成测试（契约 v4.3）：图片上传/读取、Markdown 导入草稿。

mod common;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use common::{send, setup};
use feel::api::{AppState, router};
use feel::config::Config;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use serial_test::serial;
use tower::ServiceExt;

const BOUNDARY: &str = "X-BOUNDARY-123";

fn part(name: &str, filename: Option<&str>, content_type: Option<&str>, bytes: &[u8]) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(format!("--{BOUNDARY}\r\n").as_bytes());
    match filename {
        Some(filename) => body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{name}\"; filename=\"{filename}\"\r\n")
                .as_bytes(),
        ),
        None => body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{name}\"\r\n").as_bytes(),
        ),
    }
    if let Some(content_type) = content_type {
        body.extend_from_slice(format!("Content-Type: {content_type}\r\n").as_bytes());
    }
    body.extend_from_slice(b"\r\n");
    body.extend_from_slice(bytes);
    body.extend_from_slice(b"\r\n");
    body
}

fn multipart(filename: &str, content_type: &str, bytes: &[u8]) -> Vec<u8> {
    multipart_many(vec![part(
        "file",
        Some(filename),
        Some(content_type),
        bytes,
    )])
}

fn multipart_many(parts: Vec<Vec<u8>>) -> Vec<u8> {
    let mut body = Vec::new();
    for piece in parts {
        body.extend_from_slice(&piece);
    }
    body.extend_from_slice(format!("--{BOUNDARY}--\r\n").as_bytes());
    body
}

fn png_bytes() -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.extend_from_slice(b"fake-png-body");
    bytes
}

async fn upload(app: &Router, token: Option<&str>, body: Vec<u8>) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method("POST")
        .uri("/api/v1/media")
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={BOUNDARY}"),
        );
    if let Some(token) = token {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    let response = app
        .clone()
        .oneshot(builder.body(Body::from(body)).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    };
    (status, value)
}

async fn import(
    app: &Router,
    token: Option<&str>,
    content_type: &str,
    bytes: &[u8],
) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method("POST")
        .uri("/api/v1/works/import")
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={BOUNDARY}"),
        );
    if let Some(token) = token {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    let response = app
        .clone()
        .oneshot(
            builder
                .body(Body::from(multipart_many(vec![part(
                    "file",
                    Some("article.md"),
                    Some(content_type),
                    bytes,
                )])))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    };
    (status, value)
}

async fn import_with_cover(
    app: &Router,
    token: &str,
    cover: &[u8],
    cover_type: &str,
    color: &str,
) -> (StatusCode, Value) {
    let markdown = "# 头条\n\n正文";
    let body = multipart_many(vec![
        part(
            "file",
            Some("article.md"),
            Some("text/markdown"),
            markdown.as_bytes(),
        ),
        part("cover", Some("cover.png"), Some(cover_type), cover),
        part("coverColor", None, None, color.as_bytes()),
    ]);
    let builder = Request::builder()
        .method("POST")
        .uri("/api/v1/works/import")
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={BOUNDARY}"),
        )
        .header(header::AUTHORIZATION, format!("Bearer {token}"));
    let response = app
        .clone()
        .oneshot(builder.body(Body::from(body)).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    };
    (status, value)
}

#[tokio::test]
#[serial]
async fn upload_image_then_fetch_publicly() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, token) = common::login(&app, "13800000001").await;
    let png = png_bytes();
    let (status, media) = upload(
        &app,
        Some(&token),
        multipart("cover.png", "image/png", &png),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{media}");
    assert_eq!(media["mime"], "image/png");
    assert_eq!(media["size"], png.len() as i64);
    let id = media["id"].as_str().unwrap();
    assert_eq!(media["url"], format!("/media/{id}"));

    // 公开读取，不需要 token
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1/media/{id}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "image/png");
    assert!(
        response.headers()[header::CACHE_CONTROL]
            .to_str()
            .unwrap()
            .contains("immutable")
    );
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(bytes.as_ref(), png.as_slice());
}

#[tokio::test]
#[serial]
async fn upload_requires_login_and_valid_type() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (status, body) = upload(&app, None, multipart("a.png", "image/png", &png_bytes())).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "unauthorized");

    let (_, token) = common::login(&app, "13800000001").await;

    // 非图片 → 415
    let (status, body) = upload(
        &app,
        Some(&token),
        multipart("a.txt", "text/plain", b"hello"),
    )
    .await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_eq!(body["code"], "unsupported_media_type");

    // 声明类型与文件头不一致 → 415
    let (status, _) = upload(
        &app,
        Some(&token),
        multipart("a.jpg", "image/jpeg", &png_bytes()),
    )
    .await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);

    // 不存在的 id → 404
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/media/m_nope")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
#[serial]
async fn upload_rejects_too_large_file() {
    let Some((pool, _app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let config = Config {
        database_url: "postgres://unused".to_owned(),
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        enable_dev_api: true,
        sms_mock_code: "123456".to_owned(),
        token_ttl_days: 30,
        enable_scheduler: false,
        badge_dispatch_at: (3, 0),
        rate_limit_per_minute: 0,
        uv_day_offset_minutes: 0,
        operator_phones: Vec::new(),
        max_communities_per_user: 3,
        media_dir: std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target"),
        media_max_bytes: 4,
    };
    let app = router(AppState::new(config, pool));

    let (_, token) = common::login(&app, "13800000001").await;
    let (status, body) = upload(
        &app,
        Some(&token),
        multipart("big.png", "image/png", &png_bytes()),
    )
    .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(body["code"], "payload_too_large");
}

#[tokio::test]
#[serial]
async fn import_markdown_creates_editable_draft() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, token) = common::login(&app, "13800000001").await;
    let markdown = "# 我的新文章\n\n第一段。\n第二段。\n";
    let (status, work) = import(&app, Some(&token), "text/markdown", markdown.as_bytes()).await;
    assert_eq!(status, StatusCode::CREATED, "{work}");
    assert_eq!(work["status"], "draft");
    assert_eq!(work["title"], "我的新文章");
    assert_eq!(work["body"], "第一段。\n第二段。");
    assert_eq!(work["kind"], "article");
    let id = work["id"].as_str().unwrap();

    // 草稿可以继续编辑并发布
    let (status, updated) = send(
        &app,
        "PATCH",
        &format!("/api/v1/works/{id}"),
        Some(&token),
        Some(json!({ "title": "改过的标题" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(updated["title"], "改过的标题");

    let (status, published) = send(
        &app,
        "POST",
        &format!("/api/v1/works/{id}/publish"),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(published["status"], "published");
}

#[tokio::test]
#[serial]
async fn import_falls_back_to_first_line_title() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, token) = common::login(&app, "13800000001").await;
    let (status, work) = import(
        &app,
        Some(&token),
        "text/plain",
        "普通标题行\n\n正文第一段".as_bytes(),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{work}");
    assert_eq!(work["title"], "普通标题行");
    assert_eq!(work["body"], "正文第一段");
}

#[tokio::test]
#[serial]
async fn import_rejects_bad_files() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, token) = common::login(&app, "13800000001").await;

    // 非 UTF-8
    let (status, body) = import(&app, Some(&token), "text/plain", &[0xFF, 0xFE, 0x00]).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_file");

    // 空文件
    let (status, body) = import(&app, Some(&token), "text/plain", b"").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_file");

    // 正文超过 20000 字
    let long = format!("# 标题\n{}", "字".repeat(20_001));
    let (status, body) = import(&app, Some(&token), "text/markdown", long.as_bytes()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_file");

    // 游客 → 401
    let (status, _) = import(&app, None, "text/plain", b"# t\nbody").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
#[serial]
async fn import_with_cover_saves_image() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, token) = common::login(&app, "13800000001").await;
    let (status, work) =
        import_with_cover(&app, &token, &png_bytes(), "image/png", "#FDE68A").await;
    assert_eq!(status, StatusCode::CREATED, "{work}");
    assert_eq!(work["title"], "头条");
    assert_eq!(work["body"], "正文");
    assert_eq!(work["coverColor"], "#FDE68A");
    let url = work["coverUrl"].as_str().unwrap();
    assert!(url.starts_with("/media/"), "coverUrl: {url}");

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/v1{url}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "image/png");
}

#[tokio::test]
#[serial]
async fn import_cover_must_be_image_and_within_limit() {
    let Some((pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, token) = common::login(&app, "13800000001").await;

    // 非图片封面 → 415
    let (status, body) = import_with_cover(&app, &token, b"hello", "text/plain", "#E5E7EB").await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_eq!(body["code"], "unsupported_media_type");

    // 封面超过 MEDIA_MAX_BYTES → 413
    let config = Config {
        database_url: "postgres://unused".to_owned(),
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        enable_dev_api: true,
        sms_mock_code: "123456".to_owned(),
        token_ttl_days: 30,
        enable_scheduler: false,
        badge_dispatch_at: (3, 0),
        rate_limit_per_minute: 0,
        uv_day_offset_minutes: 0,
        operator_phones: Vec::new(),
        max_communities_per_user: 3,
        media_dir: std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target"),
        media_max_bytes: 4,
    };
    let small = router(AppState::new(config, pool));
    let (_, token) = common::login(&small, "13800000001").await;
    let (status, body) =
        import_with_cover(&small, &token, &png_bytes(), "image/png", "#E5E7EB").await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(body["code"], "payload_too_large");
}

#[tokio::test]
#[serial]
async fn cover_url_accepts_uploaded_media() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, token) = common::login(&app, "13800000001").await;
    let (_, media) = upload(
        &app,
        Some(&token),
        multipart("cover.png", "image/png", &png_bytes()),
    )
    .await;
    let url = media["url"].as_str().unwrap().to_owned();

    let (status, work) = send(
        &app,
        "POST",
        "/api/v1/works",
        Some(&token),
        Some(json!({
            "title": "带封面的文章",
            "body": "正文",
            "kind": "article",
            "coverColor": "#FDE68A",
            "coverUrl": url.clone()
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{work}");
    assert_eq!(work["coverUrl"], url);
}

//! P0 集成测试：作品发布链路（创建草稿 / 编辑 / 发布）与限流。
//!
//! 契约 v1.2：`POST /works`、`PATCH /works/{id}`、`POST /works/{id}/publish`；
//! 所有接口带 429 限流声明（`RATE_LIMIT_PER_MINUTE`，0 = 关闭）。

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
use sqlx::PgPool;
use tower::ServiceExt;

fn draft_body(title: &str) -> Value {
    json!({
        "title": title,
        "body": "这是正文。\n\n第二段。",
        "kind": "article",
        "coverColor": "#FDE68A"
    })
}

async fn create(app: &Router, token: &str, body: Value) -> (StatusCode, Value) {
    send(app, "POST", "/api/v1/works", Some(token), Some(body)).await
}

#[tokio::test]
#[serial]
async fn create_draft_is_visible_only_to_author() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (u1_id, u1_token) = common::login(&app, "13800000001").await;
    let (_, u2_token) = common::login(&app, "13800000002").await;

    let (status, work) = create(&app, &u1_token, draft_body("新写的草稿")).await;
    assert_eq!(status, StatusCode::CREATED, "{work}");
    assert_eq!(work["status"], "draft");
    assert_eq!(work["authorId"], u1_id);
    assert_eq!(work["kind"], "article");
    assert!(work["publishedAt"].is_null());
    assert_eq!(work["title"], "新写的草稿");
    let id = work["id"].as_str().unwrap();

    // 作者可见，他人 404，不进任何列表
    let (status, _) = send(
        &app,
        "GET",
        &format!("/api/v1/works/{id}"),
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = send(
        &app,
        "GET",
        &format!("/api/v1/works/{id}"),
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (_, community) = send(&app, "GET", "/api/v1/community/works", None, None).await;
    assert!(!community.to_string().contains(id), "草稿不进社区列表");

    let (_, mine) = send(&app, "GET", "/api/v1/me/works", Some(&u1_token), None).await;
    assert!(!mine.to_string().contains(id), "草稿不进我的作品");
}

#[tokio::test]
#[serial]
async fn create_draft_validates_input() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };
    let (_, token) = common::login(&app, "13800000001").await;

    let long_title = "标".repeat(101);
    let long_body = "字".repeat(20_001);
    let cases = [
        json!({ "title": "", "body": "x", "kind": "article", "coverColor": "#fff" }),
        json!({ "title": long_title, "body": "x", "kind": "article", "coverColor": "#fff" }),
        json!({ "title": "标题", "body": long_body, "kind": "article", "coverColor": "#fff" }),
        json!({ "title": "视频", "body": "x", "kind": "video", "coverColor": "#fff" }),
        json!({ "title": "图文带时长", "body": "x", "kind": "article", "coverColor": "#fff", "durationSeconds": 10 }),
        json!({ "title": "非法类型", "body": "x", "kind": "podcast", "coverColor": "#fff" }),
        json!({ "title": "非法封面", "body": "x", "kind": "article", "coverColor": "  " }),
        json!({ "title": "非法链接", "body": "x", "kind": "article", "coverColor": "#fff", "coverUrl": "ftp://x" }),
        json!({ "body": "缺少标题", "kind": "article", "coverColor": "#fff" }),
    ];
    for body in cases {
        let (status, response) = create(&app, &token, body.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "应拒绝: {body}");
        assert_eq!(response["code"], "invalid_request", "应拒绝: {body}");
    }

    // 边界：100 字标题、20000 字正文、视频带时长 都可以
    let (status, _) = create(
        &app,
        &token,
        json!({ "title": "标".repeat(100), "body": "字".repeat(20_000), "kind": "article", "coverColor": "#FDE68A" }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, work) = create(
        &app,
        &token,
        json!({ "title": "视频", "body": "x", "kind": "video", "coverColor": "#86EFAC", "durationSeconds": 90 }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(work["durationSeconds"], 90);
}

#[tokio::test]
#[serial]
async fn update_draft_rules() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, u1_token) = common::login(&app, "13800000001").await;
    let (_, u2_token) = common::login(&app, "13800000002").await;

    let (_, work) = create(&app, &u1_token, draft_body("初稿")).await;
    let id = work["id"].as_str().unwrap();

    let (status, updated) = send(
        &app,
        "PATCH",
        &format!("/api/v1/works/{id}"),
        Some(&u1_token),
        Some(json!({ "title": "改过的标题", "body": "改过的正文" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(updated["title"], "改过的标题");
    assert_eq!(updated["body"], "改过的正文");
    assert_eq!(updated["status"], "draft");

    // 他人编辑 → 404（草稿本来不可见）
    let (status, _) = send(
        &app,
        "PATCH",
        &format!("/api/v1/works/{id}"),
        Some(&u2_token),
        Some(json!({ "title": "篡改" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // 已发布作品不可编辑
    let (status, _) = send(
        &app,
        "POST",
        &format!("/api/v1/works/{id}/publish"),
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = send(
        &app,
        "PATCH",
        &format!("/api/v1/works/{id}"),
        Some(&u1_token),
        Some(json!({ "title": "发布后再改" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "work_locked");
}

#[tokio::test]
#[serial]
async fn publish_makes_work_public_and_idempotent_guard() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, token) = common::login(&app, "13800000001").await;
    let (_, work) = create(&app, &token, draft_body("要发布的草稿")).await;
    let id = work["id"].as_str().unwrap().to_owned();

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
    assert!(!published["publishedAt"].is_null());
    assert!(common::is_iso_utc_millis(
        published["publishedAt"].as_str().unwrap()
    ));

    // 出现在社区列表与我的作品
    let (_, community) = send(&app, "GET", "/api/v1/community/works", None, None).await;
    assert_eq!(community[0]["id"], id, "最新发布的排最前");
    let (_, mine) = send(&app, "GET", "/api/v1/me/works", Some(&token), None).await;
    assert_eq!(mine[0]["id"], id);

    // 统计行存在：阅读上报可用
    let (status, counted) = send(
        &app,
        "POST",
        &format!("/api/v1/works/{id}/views"),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(counted["counted"], true);

    // 重复发布 → 409
    let (status, body) = send(
        &app,
        "POST",
        &format!("/api/v1/works/{id}/publish"),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "already_published");

    // 他人发布 → 404（非作者按不存在处理）
    let (_, other) = common::login(&app, "13800000002").await;
    let (status, body) = send(
        &app,
        "POST",
        &format!("/api/v1/works/{id}/publish"),
        Some(&other),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["code"], "not_found");
}

#[tokio::test]
#[serial]
async fn create_requires_login() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/works",
        None,
        Some(draft_body("游客")),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "unauthorized");
}

fn rate_limited_app(config: &Config, pool: PgPool) -> Router {
    router(AppState::new(config.clone(), pool))
}

#[tokio::test]
#[serial]
async fn rate_limit_returns_429() {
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
        rate_limit_per_minute: 2,
        uv_day_offset_minutes: 0,
        operator_phones: Vec::new(),
        max_communities_per_user: 3,
        media_dir: std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target"),
        media_max_bytes: 5 * 1024 * 1024,
    };
    let app = rate_limited_app(&config, pool);

    let (status, _) = send(&app, "GET", "/api/v1/community/works", None, None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send(&app, "GET", "/api/v1/community/works", None, None).await;
    assert_eq!(status, StatusCode::OK);

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/community/works")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(response.headers()[header::RETRY_AFTER], "60");
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["code"], "rate_limited");

    // 健康检查不限流
    for _ in 0..5 {
        let (status, _) = send(&app, "GET", "/healthz", None, None).await;
        assert_eq!(status, StatusCode::OK);
    }
}

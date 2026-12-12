//! M1 集成测试：会话、登录、登出、健康检查。
//!
//! 需要 PostgreSQL：设置 `TEST_DATABASE_URL`（或 `DATABASE_URL`）指向可清空的测试库，
//! 例如 `postgres://feel@127.0.0.1:55432/feel_test`。未设置时整组用例跳过并打印提示。

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use feel::api::{AppState, router};
use feel::config::Config;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use serial_test::serial;
use sqlx::PgPool;
use tower::ServiceExt;

async fn test_database_url() -> Option<String> {
    std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .ok()
}

async fn setup() -> Option<(PgPool, Router)> {
    let url = test_database_url().await?;
    let pool = PgPool::connect(&url).await.ok()?;
    feel::db::migrate(&pool).await.ok()?;
    sqlx::query("TRUNCATE users CASCADE")
        .execute(&pool)
        .await
        .ok()?;

    let config = Config {
        database_url: url,
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        enable_dev_api: false,
        sms_mock_code: "123456".to_owned(),
        token_ttl_days: 30,
    };
    let app = router(AppState::new(config, pool.clone()));
    Some((pool, app))
}

async fn send(
    app: &Router,
    method: &str,
    uri: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(token) = token {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    let body = match body {
        Some(value) => Body::from(value.to_string()),
        None => Body::empty(),
    };
    let response = app
        .clone()
        .oneshot(builder.body(body).unwrap())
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

fn login_body(phone: &str) -> Value {
    json!({ "phone": phone })
}

fn is_iso_utc_millis(value: &str) -> bool {
    // 2026-12-12T08:00:00.000Z
    value.len() == 24
        && value.ends_with('Z')
        && value.as_bytes()[10] == b'T'
        && value.as_bytes()[19] == b'.'
}

#[tokio::test]
#[serial]
async fn json_responses_declare_charset() {
    let Some((_pool, app)) = setup().await else {
        eprintln!("跳过：未配置 TEST_DATABASE_URL");
        return;
    };
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/session")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "application/json; charset=utf-8"
    );
}

#[tokio::test]
#[serial]
async fn healthz_reports_database_up() {
    let Some((_pool, app)) = setup().await else {
        eprintln!("跳过：未配置 TEST_DATABASE_URL");
        return;
    };
    let (status, body) = send(&app, "GET", "/healthz", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "ok");
    assert_eq!(body["db"], "up");
}

#[tokio::test]
#[serial]
async fn session_without_token_is_guest() {
    let Some((_pool, app)) = setup().await else {
        eprintln!("跳过：未配置 TEST_DATABASE_URL");
        return;
    };
    let (status, body) = send(&app, "GET", "/api/v1/session", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["signedIn"], false);
    assert!(body["user"].is_null());
}

#[tokio::test]
#[serial]
async fn login_creates_user_with_default_profile() {
    let Some((_pool, app)) = setup().await else {
        eprintln!("跳过：未配置 TEST_DATABASE_URL");
        return;
    };

    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(login_body("13800001234")),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["signedIn"], true);
    assert_eq!(body["user"]["nickname"], "用户1234");
    assert_eq!(body["user"]["initial"], "用");
    assert_eq!(body["user"]["communityId"], "c1");
    assert_eq!(body["user"]["commentCount"], 0);
    assert!(body["user"]["nicknameChangedAt"].is_null());
    assert!(
        is_iso_utc_millis(body["user"]["lastActiveAt"].as_str().unwrap()),
        "lastActiveAt 应为 ISO-8601 UTC 毫秒: {}",
        body["user"]["lastActiveAt"]
    );

    let token = body["token"]
        .as_str()
        .expect("登录响应应包含 token（G-14）");
    assert_eq!(token.len(), 64);

    let user_id = body["user"]["id"].as_str().unwrap().to_owned();
    let (status, session) = send(&app, "GET", "/api/v1/session", Some(token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(session["signedIn"], true);
    assert_eq!(session["user"]["id"], user_id);
}

#[tokio::test]
#[serial]
async fn malformed_json_returns_contract_error() {
    let Some((_pool, app)) = setup().await else {
        eprintln!("跳过：未配置 TEST_DATABASE_URL");
        return;
    };
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/auth/login")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from("{"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "application/json; charset=utf-8"
    );
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["code"], "invalid_request");
    assert!(body["message"].is_string());
}

#[tokio::test]
#[serial]
async fn login_requires_valid_phone() {
    let Some((_pool, app)) = setup().await else {
        eprintln!("跳过：未配置 TEST_DATABASE_URL");
        return;
    };
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(login_body("12345")),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_phone");
    assert!(body["message"].is_string());
}

#[tokio::test]
#[serial]
async fn login_validates_optional_code() {
    let Some((_pool, app)) = setup().await else {
        eprintln!("跳过：未配置 TEST_DATABASE_URL");
        return;
    };

    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({ "phone": "13800001234", "code": "000000" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_code");

    let (status, _body) = send(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({ "phone": "13800001234", "code": "123456" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
#[serial]
async fn same_phone_maps_to_same_user() {
    let Some((_pool, app)) = setup().await else {
        eprintln!("跳过：未配置 TEST_DATABASE_URL");
        return;
    };

    let (_, first) = send(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(login_body("13800001234")),
    )
    .await;
    let (_, second) = send(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(login_body("13800001234")),
    )
    .await;

    assert_eq!(first["user"]["id"], second["user"]["id"]);
    assert_ne!(first["token"], second["token"], "每次登录签发独立 token");

    // 两个 token 都应有效（多端登录）。
    for token in [
        first["token"].as_str().unwrap(),
        second["token"].as_str().unwrap(),
    ] {
        let (status, session) = send(&app, "GET", "/api/v1/session", Some(token), None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(session["signedIn"], true);
    }
}

#[tokio::test]
#[serial]
async fn nickname_collision_gets_stable_suffix() {
    let Some((_pool, app)) = setup().await else {
        eprintln!("跳过：未配置 TEST_DATABASE_URL");
        return;
    };

    let (_, first) = send(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(login_body("13800001234")),
    )
    .await;
    let (status, second) = send(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(login_body("13900001234")),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(first["user"]["nickname"], "用户1234");
    let nickname = second["user"]["nickname"].as_str().unwrap();
    assert_ne!(nickname, "用户1234");
    assert!(nickname.starts_with("用户1234"), "冲突时加后缀: {nickname}");
}

#[tokio::test]
#[serial]
async fn logout_invalidates_only_current_token() {
    let Some((_pool, app)) = setup().await else {
        eprintln!("跳过：未配置 TEST_DATABASE_URL");
        return;
    };

    let (_, first) = send(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(login_body("13800001234")),
    )
    .await;
    let (_, second) = send(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(login_body("13800001234")),
    )
    .await;
    let first_token = first["token"].as_str().unwrap();
    let second_token = second["token"].as_str().unwrap();

    let (status, _) = send(&app, "POST", "/api/v1/auth/logout", Some(first_token), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (_, session) = send(&app, "GET", "/api/v1/session", Some(first_token), None).await;
    assert_eq!(session["signedIn"], false, "已登出的 token 失效");

    let (_, session) = send(&app, "GET", "/api/v1/session", Some(second_token), None).await;
    assert_eq!(session["signedIn"], true, "另一台设备的 token 不受影响");

    // 未登录/失效 token 登出 → 401 unauthorized
    let (status, body) = send(&app, "POST", "/api/v1/auth/logout", Some("deadbeef"), None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "unauthorized");
}

#[tokio::test]
#[serial]
async fn expired_or_unknown_token_is_guest() {
    let Some((_pool, app)) = setup().await else {
        eprintln!("跳过：未配置 TEST_DATABASE_URL");
        return;
    };
    let (status, body) = send(&app, "GET", "/api/v1/session", Some("not-a-token"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["signedIn"], false);
    assert!(body["user"].is_null());
}

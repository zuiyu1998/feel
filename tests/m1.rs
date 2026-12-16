//! M1 集成测试：会话、登录、登出、健康检查。
//!
//! 需要 PostgreSQL：设置 `TEST_DATABASE_URL`（或 `DATABASE_URL`）指向可清空的测试库，
//! 例如 `postgres://feel@127.0.0.1:55432/feel_test`。未设置时整组用例跳过并打印提示。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use common::{send, setup};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use serial_test::serial;
use tower::ServiceExt;

#[tokio::test]
#[serial]
async fn healthz_reports_database_up() {
    let Some((_pool, app)) = setup(false).await else {
        common::skip_notice();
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
    let Some((_pool, app)) = setup(false).await else {
        common::skip_notice();
        return;
    };
    let (status, body) = send(&app, "GET", "/api/v1/session", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["signedIn"], false);
    assert!(body["user"].is_null());
}

#[tokio::test]
#[serial]
async fn json_responses_declare_charset() {
    let Some((_pool, app)) = setup(false).await else {
        common::skip_notice();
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
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "application/json; charset=utf-8"
    );
}

#[tokio::test]
#[serial]
async fn register_creates_user_and_logs_in() {
    let Some((_pool, app)) = setup(false).await else {
        common::skip_notice();
        return;
    };

    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/auth/register",
        None,
        Some(
            json!({ "phone": "13800001234", "nickname": "用户1234", "password": common::PASSWORD }),
        ),
    )
    .await;

    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["signedIn"], true);
    assert_eq!(body["user"]["nickname"], "用户1234");
    assert_eq!(body["user"]["initial"], "用");
    assert_eq!(body["user"]["role"], "member");
    assert_eq!(body["user"]["communityId"], "c1");
    assert_eq!(body["user"]["commentCount"], 0);
    assert!(!body["user"]["nicknameChangedAt"].is_null());
    assert!(
        common::is_iso_utc_millis(body["user"]["lastActiveAt"].as_str().unwrap()),
        "lastActiveAt 应为 ISO-8601 UTC 毫秒: {}",
        body["user"]["lastActiveAt"]
    );

    let token = body["token"]
        .as_str()
        .expect("注册响应应包含 token（G-14）");
    assert_eq!(token.len(), 64);
    let user_id = body["user"]["id"].as_str().unwrap().to_owned();

    let (status, session) = send(&app, "GET", "/api/v1/session", Some(token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(session["signedIn"], true);
    assert_eq!(session["user"]["id"], user_id);

    // 手机号 / 昵称冲突 → 409
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/auth/register",
        None,
        Some(json!({ "phone": "13800001234", "nickname": "另一个昵称", "password": common::PASSWORD })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "phone_exists");

    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/auth/register",
        None,
        Some(
            json!({ "phone": "13900001234", "nickname": "用户1234", "password": common::PASSWORD }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "nickname_taken");

    // 参数非法 → 400
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/auth/register",
        None,
        Some(json!({ "phone": "12345", "nickname": "用户1234", "password": common::PASSWORD })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_phone");

    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/auth/register",
        None,
        Some(json!({ "phone": "13900001234", "nickname": "短", "password": common::PASSWORD })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
#[serial]
async fn malformed_json_returns_contract_error() {
    let Some((_pool, app)) = setup(false).await else {
        common::skip_notice();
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
    let Some((_pool, app)) = setup(false).await else {
        common::skip_notice();
        return;
    };
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({ "phone": "12345", "password": common::PASSWORD })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_phone");
    assert!(body["message"].is_string());
}

#[tokio::test]
#[serial]
async fn login_requires_correct_password() {
    let Some((_pool, app)) = setup(false).await else {
        common::skip_notice();
        return;
    };

    common::register(&app, "13800001234", "用户1234").await;

    // 错误密码 → 401 invalid_credentials
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({ "phone": "13800001234", "password": "wrong-password" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "invalid_credentials");

    // 缺少密码 → 400 invalid_request
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({ "phone": "13900009999" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request");

    // 正确密码 → 200
    let (status, _body) = send(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({ "phone": "13800001234", "password": common::PASSWORD })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
#[serial]
async fn same_phone_maps_to_same_user() {
    let Some((_pool, app)) = setup(false).await else {
        common::skip_notice();
        return;
    };

    let (first_id, first_token) = common::login(&app, "13800001234").await;
    let (second_id, second_token) = common::login(&app, "13800001234").await;
    assert_eq!(first_id, second_id);
    assert_ne!(first_token, second_token, "每次登录签发独立 token");

    for token in [first_token, second_token] {
        let (status, session) = send(&app, "GET", "/api/v1/session", Some(&token), None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(session["signedIn"], true);
    }
}

#[tokio::test]
#[serial]
async fn login_unknown_phone_is_404() {
    let Some((_pool, app)) = setup(false).await else {
        common::skip_notice();
        return;
    };

    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({ "phone": "13800001234", "password": common::PASSWORD })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["code"], "account_not_found");
}

#[tokio::test]
#[serial]
async fn logout_invalidates_only_current_token() {
    let Some((_pool, app)) = setup(false).await else {
        common::skip_notice();
        return;
    };

    let (_, first_token) = common::login(&app, "13800001234").await;
    let (_, second_token) = common::login(&app, "13800001234").await;

    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/auth/logout",
        Some(&first_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (_, session) = send(&app, "GET", "/api/v1/session", Some(&first_token), None).await;
    assert_eq!(session["signedIn"], false, "已登出的 token 失效");

    let (_, session) = send(&app, "GET", "/api/v1/session", Some(&second_token), None).await;
    assert_eq!(session["signedIn"], true, "另一台设备的 token 不受影响");

    let (status, body) = send(&app, "POST", "/api/v1/auth/logout", Some("deadbeef"), None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "unauthorized");
}

#[tokio::test]
#[serial]
async fn expired_or_unknown_token_is_guest() {
    let Some((_pool, app)) = setup(false).await else {
        common::skip_notice();
        return;
    };
    let (status, body) = send(&app, "GET", "/api/v1/session", Some("not-a-token"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["signedIn"], false);
    assert!(body["user"].is_null());
}

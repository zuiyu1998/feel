//! 密码注册与密码登录集成测试（契约 v4.8）。

mod common;

use axum::http::StatusCode;
use common::{send, setup};
use serde_json::json;
use serial_test::serial;

#[tokio::test]
#[serial]
async fn register_hashes_password_and_login_verifies_it() {
    let Some((pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };
    let password = "S3cret-pass";

    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/auth/register",
        None,
        Some(json!({
            "phone": "13800007771",
            "nickname": "密码用户",
            "password": password
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let user_id = body["user"]["id"].as_str().unwrap().to_owned();

    // 数据库只存 Argon2id 哈希，不是明文
    let stored: Option<String> =
        sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1")
            .bind(&user_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    let stored = stored.expect("password_hash 非空");
    assert!(stored.starts_with("$argon2id$"), "PHC 哈希: {stored}");
    assert_ne!(stored, password);

    // 正确密码登录成功
    let (status, login) = send(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({ "phone": "13800007771", "password": password })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{login}");
    assert_eq!(login["signedIn"], true);
    assert_eq!(login["user"]["id"], user_id);

    // 错误密码 → 401 invalid_credentials
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({ "phone": "13800007771", "password": "wrong-password" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "invalid_credentials");

    // 未注册手机号 → 404 account_not_found
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({ "phone": "13800009991", "password": password })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["code"], "account_not_found");

    // 旧的无密码账号（password_hash 为 NULL）→ 401 invalid_credentials
    sqlx::query("UPDATE users SET password_hash = NULL WHERE id = $1")
        .bind(&user_id)
        .execute(&pool)
        .await
        .unwrap();
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({ "phone": "13800007771", "password": password })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "invalid_credentials");
}

#[tokio::test]
#[serial]
async fn register_validates_password_rules() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    // 缺少 password → 400 invalid_request
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/auth/register",
        None,
        Some(json!({ "phone": "13800007772", "nickname": "缺密码" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request");

    // 7 字符 → 400 invalid_password
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/auth/register",
        None,
        Some(json!({ "phone": "13800007772", "nickname": "短密码", "password": "1234567" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_password");

    // 65 字符 → 400 invalid_password
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/auth/register",
        None,
        Some(json!({
            "phone": "13800007772",
            "nickname": "长密码",
            "password": "a".repeat(65)
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_password");

    // 8 字符边界 → 201
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/auth/register",
        None,
        Some(json!({ "phone": "13800007772", "nickname": "密码八位", "password": "12345678" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // 64 字符边界 → 201
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/auth/register",
        None,
        Some(json!({ "phone": "13800007773", "nickname": "密码六四", "password": "a".repeat(64) })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
}

#[tokio::test]
#[serial]
async fn login_without_password_is_invalid_request() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({ "phone": "13800001234" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request");
}

#[tokio::test]
#[serial]
async fn demo_accounts_use_demo_password() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    // 种子演示账号可用 DEMO_PASSWORD 登录
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({ "phone": "13800000001", "password": feel::seed::DEMO_PASSWORD })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["user"]["role"], "operator");

    // 错误密码 → 401
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({ "phone": "13800000002", "password": "wrong-password" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "invalid_credentials");
}

#[tokio::test]
#[serial]
async fn change_password_requires_current_and_revokes_other_sessions() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };
    let old = "old-pass-123";
    let new = "new-pass-456";

    // 注册并建立两个会话
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/auth/register",
        None,
        Some(json!({ "phone": "13800007781", "nickname": "改密用户", "password": old })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let token1 = body["token"].as_str().unwrap().to_owned();
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({ "phone": "13800007781", "password": old })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let token2 = body["token"].as_str().unwrap().to_owned();

    // 未登录 → 401
    let (status, _) = send(
        &app,
        "PATCH",
        "/api/v1/me/password",
        None,
        Some(json!({ "currentPassword": old, "newPassword": new })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // 当前密码错误 → 400 invalid_current_password
    let (status, body) = send(
        &app,
        "PATCH",
        "/api/v1/me/password",
        Some(&token1),
        Some(json!({ "currentPassword": "wrong-current", "newPassword": new })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_current_password");

    // 新密码不合规 → 400 invalid_password
    let (status, body) = send(
        &app,
        "PATCH",
        "/api/v1/me/password",
        Some(&token1),
        Some(json!({ "currentPassword": old, "newPassword": "short" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_password");

    // 缺少字段 → 400 invalid_request
    let (status, body) = send(
        &app,
        "PATCH",
        "/api/v1/me/password",
        Some(&token1),
        Some(json!({ "currentPassword": old })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request");

    // 修改成功 → 204
    let (status, _) = send(
        &app,
        "PATCH",
        "/api/v1/me/password",
        Some(&token1),
        Some(json!({ "currentPassword": old, "newPassword": new })),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // 旧密码登录失败，新密码登录成功
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({ "phone": "13800007781", "password": old })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "invalid_credentials");
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({ "phone": "13800007781", "password": new })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // 当前会话保留，其他会话被撤销
    let (_, session) = send(&app, "GET", "/api/v1/session", Some(&token1), None).await;
    assert_eq!(session["signedIn"], true);
    let (_, session) = send(&app, "GET", "/api/v1/session", Some(&token2), None).await;
    assert_eq!(session["signedIn"], false);
}

#[tokio::test]
#[serial]
async fn reset_password_with_code_revokes_all_sessions() {
    let Some((pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };
    let old = "old-pass-123";
    let new = "new-pass-456";

    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/auth/register",
        None,
        Some(json!({ "phone": "13800007782", "nickname": "重置用户", "password": old })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let user_id = body["user"]["id"].as_str().unwrap().to_owned();
    let token = body["token"].as_str().unwrap().to_owned();

    // 验证码错误 → 400 invalid_code
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/auth/password/reset",
        None,
        Some(json!({ "phone": "13800007782", "code": "000000", "newPassword": new })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "invalid_code");

    // 未注册手机号 → 404 account_not_found
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/auth/password/reset",
        None,
        Some(json!({ "phone": "13800009999", "code": "123456", "newPassword": new })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["code"], "account_not_found");

    // 非法手机号 → 400 invalid_phone
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/auth/password/reset",
        None,
        Some(json!({ "phone": "123", "code": "123456", "newPassword": new })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_phone");

    // 新密码不合规 → 400 invalid_password
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/auth/password/reset",
        None,
        Some(json!({ "phone": "13800007782", "code": "123456", "newPassword": "short" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_password");

    // 缺少字段 → 400 invalid_request
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/auth/password/reset",
        None,
        Some(json!({ "phone": "13800007782", "code": "123456" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request");

    // 重置成功 → 204
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/auth/password/reset",
        None,
        Some(json!({ "phone": "13800007782", "code": "123456", "newPassword": new })),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // 原会话全部失效；旧密码失败，新密码成功
    let (_, session) = send(&app, "GET", "/api/v1/session", Some(&token), None).await;
    assert_eq!(session["signedIn"], false);
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({ "phone": "13800007782", "password": old })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "invalid_credentials");
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({ "phone": "13800007782", "password": new })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // 旧的无密码账号也能通过重置设置新密码
    sqlx::query("UPDATE users SET password_hash = NULL WHERE id = $1")
        .bind(&user_id)
        .execute(&pool)
        .await
        .unwrap();
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/auth/password/reset",
        None,
        Some(json!({ "phone": "13800007782", "code": "123456", "newPassword": "reset-again-789" })),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({ "phone": "13800007782", "password": "reset-again-789" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

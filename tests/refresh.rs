//! token 刷新集成测试（契约 v4.1）：轮换语义、过期、并发、登出。

mod common;

use axum::http::StatusCode;
use common::{send, setup};
use feel::auth::hash_token;
use serde_json::{Value, json};
use serial_test::serial;
use sqlx::PgPool;

/// setup(false) 会清空用户表，这里先注册（已存在则登录）。
async fn login(app: &axum::Router, phone: &str) -> Value {
    let suffix: String = phone
        .chars()
        .rev()
        .take(4)
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    let (status, body) = send(
        app,
        "POST",
        "/api/v1/auth/register",
        None,
        Some(json!({ "phone": phone, "nickname": format!("测试用户{suffix}"), "password": common::PASSWORD })),
    )
    .await;
    if status == StatusCode::CREATED {
        return body;
    }
    let (status, body) = send(
        app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({ "phone": phone, "password": common::PASSWORD })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "登录失败: {body}");
    body
}

async fn refresh(app: &axum::Router, token: Option<&str>) -> (StatusCode, Value) {
    send(app, "POST", "/api/v1/auth/refresh", token, None).await
}

async fn session(app: &axum::Router, token: &str) -> Value {
    let (status, body) = send(app, "GET", "/api/v1/session", Some(token), None).await;
    assert_eq!(status, StatusCode::OK);
    body
}

async fn token_expiry(pool: &PgPool, token: &str) -> Option<time::OffsetDateTime> {
    sqlx::query_scalar::<_, time::OffsetDateTime>(
        "SELECT expires_at FROM session_tokens WHERE token_hash = $1",
    )
    .bind(hash_token(token))
    .fetch_optional(pool)
    .await
    .unwrap()
}

#[tokio::test]
#[serial]
async fn refresh_rotates_token_and_invalidates_old() {
    let Some((pool, app)) = setup(false).await else {
        common::skip_notice();
        return;
    };

    let login_body = login(&app, "13800000001").await;
    let old_token = login_body["token"].as_str().unwrap().to_owned();
    let user_id = login_body["user"]["id"].as_str().unwrap().to_owned();
    let old_expiry = token_expiry(&pool, &old_token).await.unwrap();

    let (status, body) = refresh(&app, Some(&old_token)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["signedIn"], true);
    assert_eq!(body["user"]["id"], user_id);
    let new_token = body["token"].as_str().unwrap();
    assert_ne!(new_token, old_token, "刷新后签发新 token");

    // 旧 token 立即失效，新 token 可用
    assert_eq!(session(&app, &old_token).await["signedIn"], false);
    assert_eq!(session(&app, new_token).await["signedIn"], true);

    // 有效期从刷新时刻重新计算
    let new_expiry = token_expiry(&pool, new_token).await.unwrap();
    assert!(
        new_expiry > old_expiry,
        "新 token 过期时间延后: {new_expiry} vs {old_expiry}"
    );

    // 旧 token 不能再刷新
    let (status, body) = refresh(&app, Some(&old_token)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "unauthorized");
}

#[tokio::test]
#[serial]
async fn refresh_requires_valid_token() {
    let Some((_pool, app)) = setup(false).await else {
        common::skip_notice();
        return;
    };

    let (status, body) = refresh(&app, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "unauthorized");

    let (status, body) = refresh(&app, Some("not-a-token")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "unauthorized");
}

#[tokio::test]
#[serial]
async fn expired_token_cannot_refresh() {
    let Some((pool, app)) = setup(false).await else {
        common::skip_notice();
        return;
    };

    let body = login(&app, "13800000001").await;
    let token = body["token"].as_str().unwrap().to_owned();

    sqlx::query(
        "UPDATE session_tokens SET expires_at = now() - interval '1 day' WHERE token_hash = $1",
    )
    .bind(hash_token(&token))
    .execute(&pool)
    .await
    .unwrap();

    let (status, body) = refresh(&app, Some(&token)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "unauthorized");
}

#[tokio::test]
#[serial]
async fn concurrent_refresh_only_one_wins() {
    let Some((_pool, app)) = setup(false).await else {
        common::skip_notice();
        return;
    };

    let body = login(&app, "13800000001").await;
    let token = body["token"].as_str().unwrap().to_owned();

    let (first, second) = {
        let app_a = app.clone();
        let app_b = app.clone();
        let token_a = token.clone();
        let token_b = token.clone();
        tokio::join!(
            async move { refresh(&app_a, Some(&token_a)).await },
            async move { refresh(&app_b, Some(&token_b)).await }
        )
    };

    let statuses = [first.0, second.0];
    let ok = statuses
        .iter()
        .filter(|status| **status == StatusCode::OK)
        .count();
    assert_eq!(ok, 1, "并发刷新只能成功一次: {statuses:?}");
}

#[tokio::test]
#[serial]
async fn logout_after_refresh_invalidates_new_token() {
    let Some((_pool, app)) = setup(false).await else {
        common::skip_notice();
        return;
    };

    let body = login(&app, "13800000001").await;
    let old_token = body["token"].as_str().unwrap().to_owned();

    let (status, body) = refresh(&app, Some(&old_token)).await;
    assert_eq!(status, StatusCode::OK);
    let new_token = body["token"].as_str().unwrap().to_owned();

    let (status, _) = send(&app, "POST", "/api/v1/auth/logout", Some(&new_token), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    assert_eq!(session(&app, &new_token).await["signedIn"], false);
    let (status, _) = refresh(&app, Some(&new_token)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

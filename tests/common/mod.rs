//! 集成测试共用工具：建立连接池、迁移、清库、可选的演示数据、HTTP 调用。
#![allow(dead_code)]

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use feel::api::{AppState, router};
use feel::config::Config;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

pub fn database_url() -> Option<String> {
    std::env::var("TEST_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .ok()
}

pub fn skip_notice() {
    eprintln!("跳过：未配置 TEST_DATABASE_URL");
}

/// `with_seed = true` 时清库并写入演示数据（4 位用户、5 篇已发布作品、1 篇草稿）。
static INIT_TRACING: std::sync::Once = std::sync::Once::new();

pub async fn setup(with_seed: bool) -> Option<(PgPool, Router)> {
    INIT_TRACING.call_once(|| {
        let _ = tracing_subscriber::fmt()
            .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
            .with_test_writer()
            .try_init();
    });
    let url = database_url()?;
    let pool = PgPool::connect(&url).await.ok()?;
    feel::db::migrate(&pool).await.ok()?;

    if with_seed {
        feel::seed::reset(&pool).await.ok()?;
        feel::seed::demo_dataset(&pool).await.ok()?;
    } else {
        sqlx::query("TRUNCATE users CASCADE")
            .execute(&pool)
            .await
            .ok()?;
    }

    let config = Config {
        database_url: url,
        bind_addr: "127.0.0.1:0".parse().unwrap(),
        enable_dev_api: true,
        sms_mock_code: "123456".to_owned(),
        token_ttl_days: 30,
        enable_scheduler: false,
        badge_dispatch_at: (3, 0),
        rate_limit_per_minute: 0,
        uv_day_offset_minutes: 0,
        operator_phones: vec!["13800000001".to_owned()],
        max_communities_per_user: 3,
        media_dir: std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("test-media")
            .join(uuid::Uuid::new_v4().simple().to_string()),
        media_max_bytes: 5 * 1024 * 1024,
    };
    let app = router(AppState::new(config, pool.clone()));
    Some((pool, app))
}

pub async fn send(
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

/// 测试统一密码（与种子演示账号一致）。
pub const PASSWORD: &str = feel::seed::DEMO_PASSWORD;

/// 注册新用户，返回 (user_id, token)。
pub async fn register(app: &Router, phone: &str, nickname: &str) -> (String, String) {
    let (status, body) = send(
        app,
        "POST",
        "/api/v1/auth/register",
        None,
        Some(json!({ "phone": phone, "nickname": nickname, "password": PASSWORD })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "注册失败: {body}");
    (
        body["user"]["id"].as_str().unwrap().to_owned(),
        body["token"].as_str().unwrap().to_owned(),
    )
}

/// 用手机号登录，返回 (user_id, token)；未注册时自动注册（测试便利）。
pub async fn login(app: &Router, phone: &str) -> (String, String) {
    let (status, body) = send(
        app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({ "phone": phone, "password": PASSWORD })),
    )
    .await;
    if status == StatusCode::NOT_FOUND {
        let suffix: String = phone
            .chars()
            .filter(char::is_ascii_digit)
            .rev()
            .take(4)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        let nickname = format!("测试用户{suffix}");
        return register(app, phone, &nickname).await;
    }
    assert_eq!(status, StatusCode::OK, "登录失败: {body}");
    (
        body["user"]["id"].as_str().unwrap().to_owned(),
        body["token"].as_str().unwrap().to_owned(),
    )
}

pub fn ids(items: &Value) -> Vec<String> {
    items
        .as_array()
        .expect("应为数组")
        .iter()
        .map(|item| {
            item["id"]
                .as_str()
                .or_else(|| item["user"]["id"].as_str())
                .expect("缺少 id")
                .to_owned()
        })
        .collect()
}

pub fn is_iso_utc_millis(value: &str) -> bool {
    // 2026-12-12T08:00:00.000Z
    value.len() == 24
        && value.ends_with('Z')
        && value.as_bytes()[10] == b'T'
        && value.as_bytes()[19] == b'.'
}

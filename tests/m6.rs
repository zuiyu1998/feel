//! M6 集成测试：动态流与 `/dev/*` 演示接口。
//!
//! 演示数据：u1 与 u2 的作品/徽章、u3/u4 各 1~4 枚徽章；种子无任何反馈关系。

mod common;

use axum::http::StatusCode;
use common::{send, setup};
use serde_json::{Value, json};
use serial_test::serial;
use tower::ServiceExt;

async fn feed(app: &axum::Router, token: &str) -> Value {
    let (status, body) = send(app, "GET", "/api/v1/activity", Some(token), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

async fn connect(app: &axum::Router, a_token: &str, a_id: &str, b_token: &str, b_id: &str) {
    let (_, body) = send(
        app,
        "POST",
        &format!("/api/v1/users/{b_id}/reactions"),
        Some(a_token),
        Some(json!({ "kind": "feel" })),
    )
    .await;
    assert_eq!(body["connected"], false);
    let (_, body) = send(
        app,
        "POST",
        &format!("/api/v1/users/{a_id}/reactions"),
        Some(b_token),
        Some(json!({ "kind": "want" })),
    )
    .await;
    assert_eq!(body["connected"], true);
}

#[tokio::test]
#[serial]
async fn invalid_identifiers_are_rejected() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    // 路径里的控制字符（%00 = NUL）：PostgreSQL text 不接受，必须 400 而不是 500
    let response = app
        .clone()
        .oneshot(
            axum::http::Request::builder()
                .method("GET")
                .uri("/api/v1/works/%00")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    let (_, token) = common::login(&app, "13800000001").await;

    // 评论正文里的控制字符
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/works/a1/comments",
        Some(&token),
        Some(json!({ "body": "带 \u{0} 的评论" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request");

    // 昵称里的控制字符：替换为空格而不是报错（契约只限制长度）
    let (status, body) = send(
        &app,
        "PATCH",
        "/api/v1/me",
        Some(&token),
        Some(json!({ "nickname": "林\u{0}间", "avatarColor": "#F97316" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["nickname"], "林 间");

    // dev 接口的 body 标识
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/dev/simulate-reads",
        Some(&token),
        Some(json!({ "articleId": "", "count": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request");
}

#[tokio::test]
#[serial]
async fn activity_requires_login() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };
    let (status, body) = send(&app, "GET", "/api/v1/activity", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "unauthorized");
}

#[tokio::test]
#[serial]
async fn activity_only_contains_connected_people() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (u1_id, u1_token) = common::login(&app, "13800000001").await;
    let (u2_id, u2_token) = common::login(&app, "13800000002").await;
    connect(&app, &u1_token, &u1_id, &u2_token, &u2_id).await;

    let events = feed(&app, &u1_token).await;
    let events = events.as_array().unwrap();
    assert!(!events.is_empty(), "连接后应能看到对方动态");
    for event in events {
        assert_eq!(event["user"]["id"], "u2", "只含已连接的人");
        assert!(event["article"].is_null() || event["badge"].is_null());
    }

    // 时间倒序
    let times: Vec<&str> = events
        .iter()
        .map(|event| event["at"].as_str().unwrap())
        .collect();
    let mut sorted = times.clone();
    sorted.sort_by(|a, b| b.cmp(a));
    assert_eq!(times, sorted);

    // 作品事件带摘要与统计，徽章事件带规则描述
    let article_event = events
        .iter()
        .find(|event| event["kind"] == "article")
        .expect("应包含作品发布事件");
    assert_eq!(article_event["article"]["id"], "a2");
    assert!(
        article_event["article"]["excerpt"]
            .as_str()
            .unwrap()
            .contains("批发市场"),
        "摘要取自正文: {}",
        article_event["article"]["excerpt"]
    );
    assert_eq!(article_event["article"]["uniqueViews"], 60);
    assert!(common::is_iso_utc_millis(
        article_event["at"].as_str().unwrap()
    ));

    let badge_names: Vec<&str> = events
        .iter()
        .filter(|event| event["kind"] == "badge")
        .map(|event| event["badge"]["name"].as_str().unwrap())
        .collect();
    assert!(badge_names.contains(&"初见"), "徽章事件: {badge_names:?}");
    assert!(
        badge_names.contains(&"第一份收藏"),
        "徽章事件: {badge_names:?}"
    );
    for event in events.iter().filter(|event| event["kind"] == "badge") {
        assert_eq!(event["badge"]["articleTitle"], "凌晨四点的菜市场");
    }
}

#[tokio::test]
#[serial]
async fn activity_includes_reacted_people_without_connection() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, u1_token) = common::login(&app, "13800000001").await;
    let (_, body) = send(
        &app,
        "POST",
        "/api/v1/users/u3/reactions",
        Some(&u1_token),
        Some(json!({ "kind": "pass" })),
    )
    .await;
    assert_eq!(body["connected"], false);

    let events = feed(&app, &u1_token).await;
    let users: Vec<&str> = events
        .as_array()
        .unwrap()
        .iter()
        .map(|event| event["user"]["id"].as_str().unwrap())
        .collect();
    assert!(!users.is_empty());
    assert!(users.iter().all(|id| *id == "u3"), "只出现被反馈的人");
}

#[tokio::test]
#[serial]
async fn activity_is_limited_to_30() {
    let Some((pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    // 给 u2 追加 35 篇已发布作品（连带统计）
    sqlx::query(
        "INSERT INTO works (id, author_id, community_id, title, body, kind, status, \
                            cover_color, published_at, updated_at) \
         SELECT 'bulk-' || n, 'u2', 'c1', '批量作品 ' || n, '正文 ' || n, 'article', 'published', \
                '#E5E7EB', now() - (n || ' minutes')::interval, now() \
         FROM generate_series(1, 35) AS n",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO article_stats (article_id) \
         SELECT 'bulk-' || n FROM generate_series(1, 35) AS n",
    )
    .execute(&pool)
    .await
    .unwrap();

    let (u1_id, u1_token) = common::login(&app, "13800000001").await;
    let (u2_id, u2_token) = common::login(&app, "13800000002").await;
    connect(&app, &u1_token, &u1_id, &u2_token, &u2_id).await;

    let events = feed(&app, &u1_token).await;
    assert_eq!(events.as_array().unwrap().len(), 30, "最多 30 条");
}

#[tokio::test]
#[serial]
async fn dev_endpoints_require_login() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };
    let (status, body) = send(&app, "POST", "/api/v1/dev/reset", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "unauthorized");

    let (_, token) = common::login(&app, "13800000001").await;
    let (status, _) = send(&app, "POST", "/api/v1/dev/reset", Some(&token), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
}

#[tokio::test]
#[serial]
async fn simulate_reads_adds_unique_views() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, token) = common::login(&app, "13800000001").await;

    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/dev/simulate-reads",
        Some(&token),
        Some(json!({ "articleId": "a1", "count": 5 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["uniqueViews"], 85, "80 + 5");

    let (_, detail) = send(&app, "GET", "/api/v1/works/a1", None, None).await;
    assert_eq!(detail["stats"]["uniqueViews"], 85);

    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/dev/simulate-reads",
        Some(&token),
        Some(json!({ "articleId": "a1", "count": 0 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request");

    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/dev/simulate-reads",
        Some(&token),
        Some(json!({ "articleId": "a4", "count": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "草稿不可模拟阅读");
    assert_eq!(body["code"], "not_found");
}

#[tokio::test]
#[serial]
async fn advance_day_dispatches_badges() {
    let Some((pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    sqlx::query("UPDATE article_stats SET unique_views = 60 WHERE article_id = 'v1'")
        .execute(&pool)
        .await
        .unwrap();

    let (_, token) = common::login(&app, "13800000001").await;
    let (status, body) = send(&app, "POST", "/api/v1/dev/advance-day", Some(&token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["granted"], 1, "u3 新得「初见」");

    let (_, again) = send(&app, "POST", "/api/v1/dev/advance-day", Some(&token), None).await;
    assert_eq!(again["granted"], 0, "重复推进幂等");
}

#[tokio::test]
#[serial]
async fn reset_restores_seed_data() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, u1_token) = common::login(&app, "13800000001").await;
    let (status, _) = send(
        &app,
        "PATCH",
        "/api/v1/me",
        Some(&u1_token),
        Some(json!({ "nickname": "改过的名字", "avatarColor": "#EF4444" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = send(&app, "POST", "/api/v1/dev/reset", Some(&u1_token), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (_, detail) = send(&app, "GET", "/api/v1/users/u1", None, None).await;
    assert_eq!(detail["user"]["nickname"], "林间", "重置回种子数据");
    assert_eq!(detail["totalBadges"], 2);
}

#[tokio::test]
#[serial]
async fn switch_user_issues_token_for_target() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, token) = common::login(&app, "13800000001").await;
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/dev/switch-user",
        Some(&token),
        Some(json!({ "userId": "u3" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["signedIn"], true);
    assert_eq!(body["user"]["id"], "u3");
    let token = body["token"].as_str().unwrap();

    let (status, session) = send(&app, "GET", "/api/v1/session", Some(token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(session["user"]["id"], "u3");

    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/dev/switch-user",
        Some(token),
        Some(json!({ "userId": "nope" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["code"], "not_found");
}

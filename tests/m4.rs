//! M4 集成测试：我的主页、资料编辑、第一印象、三档反馈与连接。
//!
//! 演示数据：u1 有 2 枚徽章、u4 有 4 枚徽章（影响力 90/60/30/10），u1 发布 a1、a3。

mod common;

use axum::http::StatusCode;
use common::{send, setup};
use serde_json::{Value, json};
use serial_test::serial;

fn badge_influences(value: &Value) -> Vec<i64> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|badge| badge["influence"].as_i64().unwrap())
        .collect()
}

async fn me(app: &axum::Router, token: &str) -> Value {
    let (status, body) = send(app, "GET", "/api/v1/me", Some(token), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

#[tokio::test]
#[serial]
async fn me_requires_login() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };
    let (status, body) = send(&app, "GET", "/api/v1/me", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "unauthorized");
}

#[tokio::test]
#[serial]
async fn me_returns_preview_wall_and_stats() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, token) = common::login(&app, "13800000004").await; // u4：4 枚徽章、1 个视频
    let body = me(&app, &token).await;

    assert_eq!(body["user"]["nickname"], "小满");
    assert_eq!(badge_influences(&body["wall"]), [90, 60, 30, 10]);
    assert_eq!(
        badge_influences(&body["preview"]),
        [90, 60, 30],
        "preview = 影响力前 3（A-02）"
    );
    assert_eq!(body["stats"]["workCount"], 2, "v2 + c2 的 b2（question）");
    assert_eq!(body["stats"]["articleCount"], 0);
    assert_eq!(body["stats"]["videoCount"], 1);
    assert_eq!(body["stats"]["totalUniqueViews"], 155);
    assert_eq!(body["stats"]["totalSaves"], 1);
}

#[tokio::test]
#[serial]
async fn me_stats_count_published_works_only() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, u1_token) = common::login(&app, "13800000001").await;
    let u1 = me(&app, &u1_token).await;
    assert_eq!(u1["stats"]["workCount"], 2, "a1 + a3");
    assert_eq!(u1["stats"]["articleCount"], 2);
    assert_eq!(u1["stats"]["totalUniqueViews"], 100, "80 + 20");
    assert_eq!(u1["stats"]["totalSaves"], 2);

    let (_, u2_token) = common::login(&app, "13800000002").await;
    let u2 = me(&app, &u2_token).await;
    assert_eq!(u2["stats"]["workCount"], 1, "草稿 a4 不计入");
    assert_eq!(u2["stats"]["totalUniqueViews"], 60);
}

#[tokio::test]
#[serial]
async fn person_detail_is_readable_by_guest() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (status, body) = send(&app, "GET", "/api/v1/users/u1", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["user"]["nickname"], "林间");
    assert_eq!(body["communityName"], "Feel 社区");
    assert_eq!(badge_influences(&body["badges"]), [30, 10]);
    assert_eq!(body["totalBadges"], 2);
    assert_eq!(body["connected"], false);
    assert_eq!(body["alreadyReacted"], false);

    let (status, body) = send(&app, "GET", "/api/v1/users/nope", None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["code"], "not_found");
}

#[tokio::test]
#[serial]
async fn bidirectional_feedback_creates_connection() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, u2_token) = common::login(&app, "13800000002").await;
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/users/u1/reactions",
        Some(&u2_token),
        Some(json!({ "kind": "feel" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["connected"], false, "单向不成立连接");

    let (_, detail) = send(&app, "GET", "/api/v1/users/u1", Some(&u2_token), None).await;
    assert_eq!(detail["alreadyReacted"], true);
    assert_eq!(detail["connected"], false);

    let (_, u1_token) = common::login(&app, "13800000001").await;
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/users/u2/reactions",
        Some(&u1_token),
        Some(json!({ "kind": "want" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["connected"], true, "feel + want 双向成立即连接");

    for (viewer_token, id) in [(&u2_token, "u1"), (&u1_token, "u2")] {
        let (_, detail) = send(
            &app,
            "GET",
            &format!("/api/v1/users/{id}"),
            Some(viewer_token),
            None,
        )
        .await;
        assert_eq!(detail["connected"], true, "双方详情都显示已连接");
    }
}

#[tokio::test]
#[serial]
async fn pass_never_connects_but_does_not_disconnect() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, u1_token) = common::login(&app, "13800000001").await;
    let (_, u3_token) = common::login(&app, "13800000003").await;

    // pass + feel 不成立连接
    let (_, body) = send(
        &app,
        "POST",
        "/api/v1/users/u3/reactions",
        Some(&u1_token),
        Some(json!({ "kind": "pass" })),
    )
    .await;
    assert_eq!(body["connected"], false);
    let (_, body) = send(
        &app,
        "POST",
        "/api/v1/users/u1/reactions",
        Some(&u3_token),
        Some(json!({ "kind": "feel" })),
    )
    .await;
    assert_eq!(body["connected"], false, "pass 不参与连接");

    // 先建立 u1 ↔ u4 连接，再改成 pass，连接保持（A-05）
    let (_, u4_token) = common::login(&app, "13800000004").await;
    let (_, body) = send(
        &app,
        "POST",
        "/api/v1/users/u4/reactions",
        Some(&u1_token),
        Some(json!({ "kind": "feel" })),
    )
    .await;
    assert_eq!(body["connected"], false);
    let (_, body) = send(
        &app,
        "POST",
        "/api/v1/users/u1/reactions",
        Some(&u4_token),
        Some(json!({ "kind": "feel" })),
    )
    .await;
    assert_eq!(body["connected"], true);

    let (_, body) = send(
        &app,
        "POST",
        "/api/v1/users/u4/reactions",
        Some(&u1_token),
        Some(json!({ "kind": "pass" })),
    )
    .await;
    assert_eq!(body["connected"], true, "改档为 pass 不解除已建立的连接");
}

#[tokio::test]
#[serial]
async fn reaction_validation() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/users/u1/reactions",
        None,
        Some(json!({ "kind": "feel" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "unauthorized");

    let (_, token) = common::login(&app, "13800000001").await;

    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/users/u1/reactions",
        Some(&token),
        Some(json!({ "kind": "feel" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "不能对自己反馈");
    assert_eq!(body["code"], "invalid_request");

    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/users/nope/reactions",
        Some(&token),
        Some(json!({ "kind": "feel" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["code"], "not_found");

    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/users/u2/reactions",
        Some(&token),
        Some(json!({ "kind": "love" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request");
}

#[tokio::test]
#[serial]
async fn patch_me_updates_profile() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, token) = common::login(&app, "13800000001").await;
    let (status, body) = send(
        &app,
        "PATCH",
        "/api/v1/me",
        Some(&token),
        Some(json!({ "nickname": "林小间", "avatarColor": "#0EA5E9" })),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["nickname"], "林小间");
    assert_eq!(body["initial"], "林");
    assert_eq!(body["avatarColor"], "#0EA5E9");
    assert!(!body["nicknameChangedAt"].is_null());
    assert!(common::is_iso_utc_millis(
        body["nicknameChangedAt"].as_str().unwrap()
    ));

    let profile = me(&app, &token).await;
    assert_eq!(profile["user"]["nickname"], "林小间");
}

#[tokio::test]
#[serial]
async fn patch_me_validates_nickname_and_avatar() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, token) = common::login(&app, "13800000001").await;

    for (nickname, label) in [
        ("林", "1 个字符"),
        ("一二三四五六七八九十一二三四五六七八九十一", "21 个字符"),
    ] {
        let (status, body) = send(
            &app,
            "PATCH",
            "/api/v1/me",
            Some(&token),
            Some(json!({ "nickname": nickname, "avatarColor": "#F97316" })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{label}");
        assert_eq!(body["code"], "invalid_request");
    }

    let (status, body) = send(
        &app,
        "PATCH",
        "/api/v1/me",
        Some(&token),
        Some(json!({ "nickname": "林间", "avatarColor": "#000000" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request");

    // 缺少 avatarColor 字段
    let (status, body) = send(
        &app,
        "PATCH",
        "/api/v1/me",
        Some(&token),
        Some(json!({ "nickname": "林间" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request");

    // 昵称全局唯一
    let (status, body) = send(
        &app,
        "PATCH",
        "/api/v1/me",
        Some(&token),
        Some(json!({ "nickname": "阿岚", "avatarColor": "#F97316" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "nickname_taken");
}

#[tokio::test]
#[serial]
async fn nickname_can_only_change_once_per_30_days() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, token) = common::login(&app, "13800000001").await;

    let (status, first) = send(
        &app,
        "PATCH",
        "/api/v1/me",
        Some(&token),
        Some(json!({ "nickname": "林小间", "avatarColor": "#F97316" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let changed_at = first["nicknameChangedAt"].as_str().unwrap().to_owned();

    // 30 天内再次改名 → 锁定
    let (status, body) = send(
        &app,
        "PATCH",
        "/api/v1/me",
        Some(&token),
        Some(json!({ "nickname": "林小间二", "avatarColor": "#F97316" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "nickname_locked");

    // 只改头像不受限制，也不刷新改名时间
    let (status, body) = send(
        &app,
        "PATCH",
        "/api/v1/me",
        Some(&token),
        Some(json!({ "nickname": "林小间", "avatarColor": "#EF4444" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["avatarColor"], "#EF4444");
    assert_eq!(
        body["nicknameChangedAt"], changed_at,
        "未改昵称时 nicknameChangedAt 不变"
    );
}

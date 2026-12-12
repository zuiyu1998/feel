//! M3 集成测试：两级评论、排序、校验、删除级联与计数。
//!
//! 演示数据里 a1 有两条一级评论（c2 较新、c1 较旧），c1 下两条回复 c3、c4（c4 是「回复 @林间」）。

mod common;

use axum::http::StatusCode;
use common::{ids, send, setup};
use serde_json::{Value, json};
use serial_test::serial;

async fn threads(app: &axum::Router, work_id: &str) -> Value {
    let (status, body) = send(
        app,
        "GET",
        &format!("/api/v1/works/{work_id}/comments"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

async fn member_counts(app: &axum::Router, user_id: &str) -> (i64, i64) {
    let (status, members) = send(app, "GET", "/api/v1/community/members", None, None).await;
    assert_eq!(status, StatusCode::OK);
    let member = members
        .as_array()
        .unwrap()
        .iter()
        .find(|member| member["user"]["id"] == user_id)
        .unwrap_or_else(|| panic!("成员列表缺少 {user_id}"));
    (
        member["user"]["commentCount"].as_i64().unwrap(),
        member["user"]["repliesReceived"].as_i64().unwrap(),
    )
}

#[tokio::test]
#[serial]
async fn list_threads_orders_roots_desc_and_replies_asc() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let body = threads(&app, "a1").await;
    assert_eq!(body.as_array().unwrap().len(), 2, "两条一级评论");

    let newest = &body[0];
    assert_eq!(newest["comment"]["id"], "c2", "一级评论按时间倒序");
    assert_eq!(newest["comment"]["author"]["nickname"], "河边的猫");
    assert!(newest["replies"].as_array().unwrap().is_empty());

    let older = &body[1];
    assert_eq!(older["comment"]["id"], "c1");
    assert_eq!(ids(&older["replies"]), ["c3", "c4"], "回复按时间正序");

    let c4 = &older["replies"][1];
    assert_eq!(c4["replyToUserId"], "u1");
    assert_eq!(c4["replyToNickname"], "林间");
    assert_eq!(c4["parentId"], "c1");
    assert!(common::is_iso_utc_millis(c4["createdAt"].as_str().unwrap()));

    // c3 是直接回复一级评论，不记录「回复 @」
    let c3 = &older["replies"][0];
    assert!(c3["replyToUserId"].is_null());
    assert!(c3["replyToNickname"].is_null());
}

#[tokio::test]
#[serial]
async fn guest_can_read_but_not_post() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (status, _) = send(&app, "GET", "/api/v1/works/a1/comments", None, None).await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/works/a1/comments",
        None,
        Some(json!({ "body": "游客留言" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "unauthorized");
}

#[tokio::test]
#[serial]
async fn post_comment_returns_created_and_shows_first() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, token) = common::login(&app, "13800000001").await;
    let (status, comment) = send(
        &app,
        "POST",
        "/api/v1/works/a1/comments",
        Some(&token),
        Some(json!({ "body": "  写得很细腻。  " })),
    )
    .await;

    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(comment["articleId"], "a1");
    assert_eq!(comment["authorId"], "u1");
    assert_eq!(comment["author"]["nickname"], "林间");
    assert_eq!(comment["body"], "写得很细腻。", "正文去首尾空白");
    assert!(comment["parentId"].is_null());
    assert!(comment["replyToUserId"].is_null());
    assert!(common::is_iso_utc_millis(
        comment["createdAt"].as_str().unwrap()
    ));

    let body = threads(&app, "a1").await;
    assert_eq!(body[0]["comment"]["id"], comment["id"], "新评论排最前");
    assert_eq!(body.as_array().unwrap().len(), 3);
}

#[tokio::test]
#[serial]
async fn reply_to_reply_is_normalized_to_root() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, token) = common::login(&app, "13800000001").await;
    let (status, reply) = send(
        &app,
        "POST",
        "/api/v1/works/a1/comments",
        Some(&token),
        Some(json!({ "body": "那就这么说定了。", "parentId": "c4" })),
    )
    .await;

    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(reply["parentId"], "c1", "回复的回复挂到一级评论下");
    assert_eq!(reply["replyToUserId"], "u2");
    assert_eq!(reply["replyToNickname"], "阿岚");

    let body = threads(&app, "a1").await;
    let c1_thread = &body[1];
    assert_eq!(c1_thread["comment"]["id"], "c1");
    assert_eq!(
        ids(&c1_thread["replies"]),
        ["c3", "c4", reply["id"].as_str().unwrap()],
        "新回复追加在末尾（正序）"
    );
}

#[tokio::test]
#[serial]
async fn body_validation_boundaries() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, token) = common::login(&app, "13800000001").await;

    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/works/a1/comments",
        Some(&token),
        Some(json!({ "body": "   " })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "comment_empty");

    let too_long = "好".repeat(201);
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/works/a1/comments",
        Some(&token),
        Some(json!({ "body": too_long })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "comment_too_long");

    // 200 个中文字符正好在上限内（按 Unicode 标量计数，G-13）
    let exactly_max = "好".repeat(200);
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/works/a1/comments",
        Some(&token),
        Some(json!({ "body": exactly_max })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // 缺少 body → 400
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/works/a1/comments",
        Some(&token),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request");
}

#[tokio::test]
#[serial]
async fn only_author_can_delete_and_replies_cascade() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    // 删除前：u2 有 2 条评论（c1 一级 + c4 回复），收到 2 条回复；u1 有 1 条（c3）
    assert_eq!(member_counts(&app, "u2").await, (2, 2));
    assert_eq!(member_counts(&app, "u1").await, (1, 0));

    let (_, u1_token) = common::login(&app, "13800000001").await;
    let (status, body) = send(&app, "DELETE", "/api/v1/comments/c1", Some(&u1_token), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "不能删他人评论");
    assert_eq!(body["code"], "forbidden");

    let (_, u2_token) = common::login(&app, "13800000002").await;
    let (status, _) = send(&app, "DELETE", "/api/v1/comments/c1", Some(&u2_token), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // c1 与其回复 c3、c4 一并消失
    let body = threads(&app, "a1").await;
    assert_eq!(body.as_array().unwrap().len(), 1, "只剩 c2");
    assert_eq!(body[0]["comment"]["id"], "c2");
    assert!(body[0]["replies"].as_array().unwrap().is_empty());

    // 计数按明细回填
    assert_eq!(member_counts(&app, "u2").await, (0, 0));
    assert_eq!(member_counts(&app, "u1").await, (0, 0));
    assert_eq!(member_counts(&app, "u3").await, (1, 0));

    // 再删一次 → 404
    let (status, body) = send(&app, "DELETE", "/api/v1/comments/c1", Some(&u2_token), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["code"], "not_found");
}

#[tokio::test]
#[serial]
async fn reply_updates_counts() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    assert_eq!(member_counts(&app, "u2").await, (2, 2));

    let (_, token) = common::login(&app, "13800000001").await;
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/works/a1/comments",
        Some(&token),
        Some(json!({ "body": "再补一句。", "parentId": "c1" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let (u1_comments, _) = member_counts(&app, "u1").await;
    assert_eq!(u1_comments, 2, "回复作者评论数 +1");
    let (_, u2_replies) = member_counts(&app, "u2").await;
    assert_eq!(u2_replies, 3, "一级评论作者收到的回复 +1");
}

#[tokio::test]
#[serial]
async fn draft_and_unknown_work_are_not_found() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, token) = common::login(&app, "13800000001").await;

    for work_id in ["a4", "nope"] {
        let (status, body) = send(
            &app,
            "GET",
            &format!("/api/v1/works/{work_id}/comments"),
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{work_id}");
        assert_eq!(body["code"], "not_found");

        let (status, _) = send(
            &app,
            "POST",
            &format!("/api/v1/works/{work_id}/comments"),
            Some(&token),
            Some(json!({ "body": "评论" })),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{work_id}");
    }

    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/works/a1/comments",
        Some(&token),
        Some(json!({ "body": "评论", "parentId": "c999" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "父评论不存在");

    let (status, _) = send(&app, "DELETE", "/api/v1/comments/c999", Some(&token), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

//! v3 集成测试：评论点赞/编辑/举报、作品下架/删除、举报审核。

mod common;

use axum::http::StatusCode;
use common::{send, setup};
use serde_json::json;
use serial_test::serial;

#[tokio::test]
#[serial]
async fn comment_like_toggles_and_is_visible_to_viewer() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, token) = common::login(&app, "13800000001").await;

    let (status, body) = send(&app, "PUT", "/api/v1/comments/c1/like", Some(&token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["liked"], true);

    let (_, threads) = send(&app, "GET", "/api/v1/works/a1/comments", Some(&token), None).await;
    let c1 = threads
        .as_array()
        .unwrap()
        .iter()
        .find(|thread| thread["comment"]["id"] == "c1")
        .unwrap();
    assert_eq!(c1["comment"]["likes"], 1);
    assert_eq!(c1["comment"]["liked"], true);

    // 游客看不到 liked，但仍看到计数
    let (_, guest_threads) = send(&app, "GET", "/api/v1/works/a1/comments", None, None).await;
    let guest_c1 = guest_threads
        .as_array()
        .unwrap()
        .iter()
        .find(|thread| thread["comment"]["id"] == "c1")
        .unwrap();
    assert_eq!(guest_c1["comment"]["likes"], 1);
    assert_eq!(guest_c1["comment"]["liked"], false);

    // 再次点击取消
    let (_, body) = send(&app, "PUT", "/api/v1/comments/c1/like", Some(&token), None).await;
    assert_eq!(body["liked"], false);
    let (_, threads) = send(&app, "GET", "/api/v1/works/a1/comments", None, None).await;
    let c1 = threads
        .as_array()
        .unwrap()
        .iter()
        .find(|thread| thread["comment"]["id"] == "c1")
        .unwrap();
    assert_eq!(c1["comment"]["likes"], 0);

    // 游客点赞 401；不存在的评论 404
    let (status, body) = send(&app, "PUT", "/api/v1/comments/c1/like", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "unauthorized");
    let (status, _) = send(
        &app,
        "PUT",
        "/api/v1/comments/c999/like",
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
#[serial]
async fn comment_edit_rules() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, token) = common::login(&app, "13800000001").await;

    // 自己的评论 c3 可以编辑，写入 editedAt
    let (status, body) = send(
        &app,
        "PATCH",
        "/api/v1/comments/c3",
        Some(&token),
        Some(json!({ "body": "改过之后的回复" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["body"], "改过之后的回复");
    assert!(!body["editedAt"].is_null());
    assert!(common::is_iso_utc_millis(
        body["editedAt"].as_str().unwrap()
    ));

    // 别人的评论 → 403
    let (status, body) = send(
        &app,
        "PATCH",
        "/api/v1/comments/c1",
        Some(&token),
        Some(json!({ "body": "篡改" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "forbidden");

    // 空正文 → 400；不存在 → 404
    let (status, body) = send(
        &app,
        "PATCH",
        "/api/v1/comments/c3",
        Some(&token),
        Some(json!({ "body": "   " })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "comment_empty");

    let (status, _) = send(
        &app,
        "PATCH",
        "/api/v1/comments/c999",
        Some(&token),
        Some(json!({ "body": "x" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
#[serial]
async fn report_comment_creates_pending_and_dedupes() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, token) = common::login(&app, "13800000001").await;

    let (status, report) = send(
        &app,
        "POST",
        "/api/v1/comments/c1/reports",
        Some(&token),
        Some(json!({ "reason": "人身攻击" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{report}");
    assert_eq!(report["targetType"], "comment");
    assert_eq!(report["targetId"], "c1");
    assert_eq!(report["status"], "pending");
    assert!(report["reviewedAt"].is_null());
    assert!(common::is_iso_utc_millis(
        report["createdAt"].as_str().unwrap()
    ));

    // 同一用户重复举报 → 409
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/comments/c1/reports",
        Some(&token),
        Some(json!({ "reason": "再举报一次" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "already_reported");

    // 空理由 400；不存在的评论 404；游客 401
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/comments/c1/reports",
        Some(&token),
        Some(json!({ "reason": "  " })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/comments/c999/reports",
        Some(&token),
        Some(json!({ "reason": "x" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/comments/c1/reports",
        None,
        Some(json!({ "reason": "x" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
#[serial]
async fn moderation_requires_role_and_lists_reports() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    // 未登录 → 401
    let (status, body) = send(&app, "GET", "/api/v1/moderation/reports", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "unauthorized");

    // 普通成员 → 403
    let (_, member_token) = common::login(&app, "13800000003").await;
    let (status, body) = send(
        &app,
        "GET",
        "/api/v1/moderation/reports",
        Some(&member_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "forbidden");

    // 运营账号（OPERATOR_PHONES 登录时提升）→ 200
    let (_, operator_token) = common::login(&app, "13800000001").await;
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/comments/c1/reports",
        Some(&member_token),
        Some(json!({ "reason": "广告" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, reports) = send(
        &app,
        "GET",
        "/api/v1/moderation/reports",
        Some(&operator_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let reports = reports.as_array().unwrap();
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0]["targetId"], "c1");
    assert_eq!(reports[0]["status"], "pending");
    let report_id = reports[0]["id"].as_str().unwrap().to_owned();

    // dismiss 后不再出现在 pending 列表
    let (status, resolved) = send(
        &app,
        "POST",
        &format!("/api/v1/moderation/reports/{report_id}/resolve"),
        Some(&operator_token),
        Some(json!({ "decision": "dismiss", "note": "不构成违规" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{resolved}");
    assert_eq!(resolved["status"], "dismissed");
    assert!(!resolved["reviewedAt"].is_null());
    assert_eq!(resolved["note"], "不构成违规");

    let (_, pending) = send(
        &app,
        "GET",
        "/api/v1/moderation/reports",
        Some(&operator_token),
        None,
    )
    .await;
    assert_eq!(pending.as_array().unwrap().len(), 0);

    // 重复处理 → 409
    let (status, body) = send(
        &app,
        "POST",
        &format!("/api/v1/moderation/reports/{report_id}/resolve"),
        Some(&operator_token),
        Some(json!({ "decision": "dismiss" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "already_resolved");
}

#[tokio::test]
#[serial]
async fn moderation_delete_comment_removes_it() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, member_token) = common::login(&app, "13800000003").await;
    let (_, report) = send(
        &app,
        "POST",
        "/api/v1/comments/c1/reports",
        Some(&member_token),
        Some(json!({ "reason": "违规" })),
    )
    .await;
    let report_id = report["id"].as_str().unwrap().to_owned();

    let (_, operator_token) = common::login(&app, "13800000001").await;
    let (status, resolved) = send(
        &app,
        "POST",
        &format!("/api/v1/moderation/reports/{report_id}/resolve"),
        Some(&operator_token),
        Some(json!({ "decision": "delete_comment" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(resolved["status"], "resolved");

    // c1 及其回复被删除
    let (_, threads) = send(&app, "GET", "/api/v1/works/a1/comments", None, None).await;
    let ids: Vec<&str> = threads
        .as_array()
        .unwrap()
        .iter()
        .map(|thread| thread["comment"]["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["c2"]);
}

#[tokio::test]
#[serial]
async fn seeded_moderator_can_review_reports() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    // u2 在种子数据里是 moderator
    let (_, moderator_token) = common::login(&app, "13800000002").await;
    let (status, reports) = send(
        &app,
        "GET",
        "/api/v1/moderation/reports",
        Some(&moderator_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(reports.as_array().unwrap().len(), 0);

    // 但 moderator 不能改角色（仅 operator）
    let (status, body) = send(
        &app,
        "PATCH",
        "/api/v1/moderation/users/u3/role",
        Some(&moderator_token),
        Some(json!({ "role": "moderator" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "forbidden");
}

async fn create_and_publish(app: &axum::Router, token: &str, title: &str) -> String {
    let (status, work) = send(
        app,
        "POST",
        "/api/v1/works",
        Some(token),
        Some(json!({ "title": title, "body": "正文", "kind": "article", "coverColor": "#FDE68A" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let id = work["id"].as_str().unwrap().to_owned();
    let (status, _) = send(
        app,
        "POST",
        &format!("/api/v1/works/{id}/publish"),
        Some(token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    id
}

#[tokio::test]
#[serial]
async fn unpublish_returns_work_to_draft() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, token) = common::login(&app, "13800000001").await;
    let id = create_and_publish(&app, &token, "待下架作品").await;

    let (status, work) = send(
        &app,
        "POST",
        &format!("/api/v1/works/{id}/unpublish"),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(work["status"], "draft");
    assert!(work["publishedAt"].is_null());

    // 已在草稿状态 → 409
    let (status, body) = send(
        &app,
        "POST",
        &format!("/api/v1/works/{id}/unpublish"),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "not_published");

    // 他人作品 → 404
    let (_, other) = common::login(&app, "13800000002").await;
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/works/a1/unpublish",
        Some(&other),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
#[serial]
async fn delete_hides_work_everywhere() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, token) = common::login(&app, "13800000001").await;
    let id = create_and_publish(&app, &token, "要删除的作品").await;

    let (status, _) = send(
        &app,
        "DELETE",
        &format!("/api/v1/works/{id}"),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // 详情 404，列表里消失，评论也不可见
    let (status, _) = send(&app, "GET", &format!("/api/v1/works/{id}"), None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (_, community) = send(&app, "GET", "/api/v1/community/works", None, None).await;
    assert!(!community.to_string().contains(&id));

    let (_, mine) = send(
        &app,
        "GET",
        "/api/v1/me/works?status=all",
        Some(&token),
        None,
    )
    .await;
    assert!(!mine.to_string().contains(&id));

    let (status, _) = send(
        &app,
        "GET",
        &format!("/api/v1/works/{id}/comments"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // 再删一次 → 404
    let (status, _) = send(
        &app,
        "DELETE",
        &format!("/api/v1/works/{id}"),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

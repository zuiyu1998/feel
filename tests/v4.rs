//! v4 集成测试：用户角色体系 + 作品举报。

mod common;

use axum::http::StatusCode;
use common::{send, setup};
use serde_json::json;
use serial_test::serial;

#[tokio::test]
#[serial]
async fn login_returns_role_and_promotes_operator() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    // 新注册用户 → member
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/auth/register",
        None,
        Some(json!({ "phone": "13800009999", "nickname": "新来的", "password": common::PASSWORD })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body["user"]["role"], "member");

    // OPERATOR_PHONES 中的手机号 → operator
    let (_, operator) = send(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({ "phone": "13800000001", "password": common::PASSWORD })),
    )
    .await;
    assert_eq!(operator["user"]["role"], "operator");

    // 种子里的 moderator
    let (_, moderator) = send(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({ "phone": "13800000002", "password": common::PASSWORD })),
    )
    .await;
    assert_eq!(moderator["user"]["role"], "moderator");
}

#[tokio::test]
#[serial]
async fn work_report_flow_and_duplicate_guard() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, member_token) = common::login(&app, "13800000003").await;

    let (status, report) = send(
        &app,
        "POST",
        "/api/v1/works/a2/reports",
        Some(&member_token),
        Some(json!({ "reason": "内容不实" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{report}");
    assert_eq!(report["targetType"], "work");
    assert_eq!(report["targetId"], "a2");
    assert_eq!(report["status"], "pending");

    // 重复举报 → 409
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/works/a2/reports",
        Some(&member_token),
        Some(json!({ "reason": "再来一次" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "already_reported");

    // 不存在的作品 → 404；游客 → 401
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/works/nope/reports",
        Some(&member_token),
        Some(json!({ "reason": "x" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/works/a2/reports",
        None,
        Some(json!({ "reason": "x" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
#[serial]
async fn resolve_delete_work_soft_deletes() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, member_token) = common::login(&app, "13800000003").await;
    let (_, report) = send(
        &app,
        "POST",
        "/api/v1/works/a2/reports",
        Some(&member_token),
        Some(json!({ "reason": "违规内容" })),
    )
    .await;
    let report_id = report["id"].as_str().unwrap().to_owned();

    // 决定与对象不匹配 → 400
    let (_, moderator_token) = common::login(&app, "13800000002").await;
    let (status, body) = send(
        &app,
        "POST",
        &format!("/api/v1/moderation/reports/{report_id}/resolve"),
        Some(&moderator_token),
        Some(json!({ "decision": "delete_comment" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request");

    // delete_work → 软删除作品
    let (status, resolved) = send(
        &app,
        "POST",
        &format!("/api/v1/moderation/reports/{report_id}/resolve"),
        Some(&moderator_token),
        Some(json!({ "decision": "delete_work" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "resolve failed: {resolved}");
    assert_eq!(resolved["status"], "resolved");

    let (status, _) = send(&app, "GET", "/api/v1/works/a2", None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, community) = send(&app, "GET", "/api/v1/community/works", None, None).await;
    assert!(!community.to_string().contains("\"a2\""));

    // 举报列表里能看到处理结果
    let (_, reports) = send(
        &app,
        "GET",
        "/api/v1/moderation/reports?status=resolved",
        Some(&moderator_token),
        None,
    )
    .await;
    assert_eq!(reports.as_array().unwrap().len(), 1);
    assert_eq!(reports[0]["targetType"], "work");
}

#[tokio::test]
#[serial]
async fn operator_can_change_roles_but_not_own() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, operator_token) = common::login(&app, "13800000001").await;

    let (status, user) = send(
        &app,
        "PATCH",
        "/api/v1/moderation/users/u4/role",
        Some(&operator_token),
        Some(json!({ "role": "moderator" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{user}");
    assert_eq!(user["role"], "moderator");

    // 新 moderator 可以审核
    let (_, u4_token) = common::login(&app, "13800000004").await;
    let (status, _) = send(
        &app,
        "GET",
        "/api/v1/moderation/reports",
        Some(&u4_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // 改回 member 后不能审核
    let (_, _) = send(
        &app,
        "PATCH",
        "/api/v1/moderation/users/u4/role",
        Some(&operator_token),
        Some(json!({ "role": "member" })),
    )
    .await;
    let (status, _) = send(
        &app,
        "GET",
        "/api/v1/moderation/reports",
        Some(&u4_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // 不能修改自己的角色；非法角色 400
    let (status, body) = send(
        &app,
        "PATCH",
        "/api/v1/moderation/users/u1/role",
        Some(&operator_token),
        Some(json!({ "role": "member" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request");

    let (status, _) = send(
        &app,
        "PATCH",
        "/api/v1/moderation/users/u4/role",
        Some(&operator_token),
        Some(json!({ "role": "admin" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
#[serial]
async fn member_cannot_change_roles() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, member_token) = common::login(&app, "13800000004").await;
    let (status, body) = send(
        &app,
        "PATCH",
        "/api/v1/moderation/users/u3/role",
        Some(&member_token),
        Some(json!({ "role": "moderator" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "forbidden");
}

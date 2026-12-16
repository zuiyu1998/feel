//! RBAC 集成测试（契约 v4.6）：角色 → 权限映射、Session.permissions、用户列表管理。

mod common;

use axum::http::StatusCode;
use common::{send, setup};
use serde_json::{Value, json};
use serial_test::serial;

fn perms(value: &Value) -> Vec<String> {
    value["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item.as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
#[serial]
async fn session_exposes_role_permissions() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    // 游客：空权限数组
    let (status, guest) = send(&app, "GET", "/api/v1/session", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(perms(&guest), Vec::<String>::new());

    // 新注册成员：无管理权限
    let (status, member) = send(
        &app,
        "POST",
        "/api/v1/auth/register",
        None,
        Some(
            json!({ "phone": "13800008888", "nickname": "普通成员", "password": common::PASSWORD }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(perms(&member), Vec::<String>::new());

    // moderator：reports:read + reports:resolve
    let (_, moderator) = send(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({ "phone": "13800000002", "password": common::PASSWORD })),
    )
    .await;
    assert_eq!(
        perms(&moderator),
        vec!["reports:read".to_owned(), "reports:resolve".to_owned()]
    );
    let moderator_token = moderator["token"].as_str().unwrap();

    // operator：额外 roles:manage（OPERATOR_PHONES 引导）
    let (_, operator) = send(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({ "phone": "13800000001", "password": common::PASSWORD })),
    )
    .await;
    assert_eq!(
        perms(&operator),
        vec![
            "reports:read".to_owned(),
            "reports:resolve".to_owned(),
            "roles:manage".to_owned()
        ]
    );

    // GET /session 与 refresh 都带回权限
    let (_, session) = send(&app, "GET", "/api/v1/session", Some(moderator_token), None).await;
    assert_eq!(
        perms(&session),
        vec!["reports:read".to_owned(), "reports:resolve".to_owned()]
    );

    let (status, refreshed) = send(
        &app,
        "POST",
        "/api/v1/auth/refresh",
        Some(moderator_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        perms(&refreshed),
        vec!["reports:read".to_owned(), "reports:resolve".to_owned()]
    );
}

#[tokio::test]
#[serial]
async fn operator_lists_users_with_role_filter_and_pagination() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, operator_token) = common::login(&app, "13800000001").await;

    let (status, users) = send(
        &app,
        "GET",
        "/api/v1/moderation/users",
        Some(&operator_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{users}");
    let ids: Vec<&str> = users
        .as_array()
        .unwrap()
        .iter()
        .map(|user| user["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids.len(), 4, "种子 4 个用户: {ids:?}");
    for expected in ["u1", "u2", "u3", "u4"] {
        assert!(ids.contains(&expected), "缺少 {expected}: {ids:?}");
    }

    // 角色筛选
    let (_, moderators) = send(
        &app,
        "GET",
        "/api/v1/moderation/users?role=moderator",
        Some(&operator_token),
        None,
    )
    .await;
    let ids: Vec<&str> = moderators
        .as_array()
        .unwrap()
        .iter()
        .map(|user| user["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["u2"]);

    let (_, operators) = send(
        &app,
        "GET",
        "/api/v1/moderation/users?role=operator",
        Some(&operator_token),
        None,
    )
    .await;
    let ids: Vec<&str> = operators
        .as_array()
        .unwrap()
        .iter()
        .map(|user| user["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["u1"]);

    let (status, body) = send(
        &app,
        "GET",
        "/api/v1/moderation/users?role=admin",
        Some(&operator_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request");

    // keyset 分页：第一页 2 个，第二页 2 个且不重复
    let (_, first) = send(
        &app,
        "GET",
        "/api/v1/moderation/users?limit=2",
        Some(&operator_token),
        None,
    )
    .await;
    let first_ids: Vec<String> = first
        .as_array()
        .unwrap()
        .iter()
        .map(|user| user["id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(first_ids.len(), 2);

    let cursor = first_ids.last().unwrap();
    let (_, second) = send(
        &app,
        "GET",
        &format!("/api/v1/moderation/users?limit=2&cursor={cursor}"),
        Some(&operator_token),
        None,
    )
    .await;
    let second_ids: Vec<String> = second
        .as_array()
        .unwrap()
        .iter()
        .map(|user| user["id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(second_ids.len(), 2);
    for id in &first_ids {
        assert!(!second_ids.contains(id), "分页重复: {id}");
    }

    // 未知游标 → 空数组
    let (status, empty) = send(
        &app,
        "GET",
        "/api/v1/moderation/users?cursor=u_does_not_exist",
        Some(&operator_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(empty.as_array().unwrap().len(), 0);
}

#[tokio::test]
#[serial]
async fn user_list_requires_roles_manage_permission() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    // 游客 → 401
    let (status, body) = send(&app, "GET", "/api/v1/moderation/users", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "unauthorized");

    // member → 403
    let (_, member_token) = common::login(&app, "13800000003").await;
    let (status, body) = send(
        &app,
        "GET",
        "/api/v1/moderation/users",
        Some(&member_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "forbidden");

    // moderator → 403
    let (_, moderator_token) = common::login(&app, "13800000002").await;
    let (status, _) = send(
        &app,
        "GET",
        "/api/v1/moderation/users",
        Some(&moderator_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
#[serial]
async fn role_change_updates_effective_permissions() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, operator_token) = common::login(&app, "13800000001").await;
    let (_, u3_token) = common::login(&app, "13800000003").await;

    // 初始 member：无审核权限
    let (status, _) = send(
        &app,
        "GET",
        "/api/v1/moderation/reports",
        Some(&u3_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // 晋升 moderator 后同一 token 立即拥有 reports:read
    let (status, _) = send(
        &app,
        "PATCH",
        "/api/v1/moderation/users/u3/role",
        Some(&operator_token),
        Some(json!({ "role": "moderator" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, session) = send(&app, "GET", "/api/v1/session", Some(&u3_token), None).await;
    assert_eq!(
        perms(&session),
        vec!["reports:read".to_owned(), "reports:resolve".to_owned()]
    );
    let (status, _) = send(
        &app,
        "GET",
        "/api/v1/moderation/reports",
        Some(&u3_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // 降回 member 后权限立即收回
    let (status, _) = send(
        &app,
        "PATCH",
        "/api/v1/moderation/users/u3/role",
        Some(&operator_token),
        Some(json!({ "role": "member" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send(
        &app,
        "GET",
        "/api/v1/moderation/reports",
        Some(&u3_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (_, session) = send(&app, "GET", "/api/v1/session", Some(&u3_token), None).await;
    assert_eq!(perms(&session), Vec::<String>::new());
}

//! 社区迭代 3 集成测试（契约 v5.2）：成员移除、转让 owner、禁言/封禁、社区统计、动态按社区过滤。

mod common;

use axum::http::StatusCode;
use common::{send, setup};
use serde_json::{Value, json};
use serial_test::serial;

fn ids(value: &Value) -> Vec<String> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            item["id"]
                .as_str()
                .or_else(|| item["user"]["id"].as_str())
                .or_else(|| item["community"]["id"].as_str())
                .unwrap_or_else(|| panic!("no id in {item}"))
                .to_owned()
        })
        .collect()
}

#[tokio::test]
#[serial]
async fn member_removal_flow() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, u1_token) = common::login(&app, "13800000001").await;
    let (_, u2_token) = common::login(&app, "13800000002").await;
    let (_, u3_token) = common::login(&app, "13800000003").await;
    let (_, u4_token) = common::login(&app, "13800000004").await;

    // 未登录 401；普通成员 / 社区 moderator 无权移除
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/members/u4",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/members/u4",
        Some(&u3_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/members/u4",
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // 升 u2 为 admin 后可移除成员 u4（主社区切到 c2）
    let (status, _) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c1/members/u2/role",
        Some(&u1_token),
        Some(json!({ "role": "admin" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/members/u4",
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, session) = send(&app, "GET", "/api/v1/session", Some(&u4_token), None).await;
    assert_eq!(session["user"]["communityId"], "c2");
    let (_, members) = send(&app, "GET", "/api/v1/communities/c1/members", None, None).await;
    assert_eq!(ids(&members), ["u1", "u2", "u3"]);
    let (_, c1) = send(&app, "GET", "/api/v1/communities/c1", None, None).await;
    assert_eq!(c1["memberCount"], 3);

    // 被移除后不能再向 c1 发帖（但仍可在 c2 发帖）
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/works",
        Some(&u4_token),
        Some(json!({
            "title": "移除后发帖",
            "body": "正文",
            "kind": "article",
            "coverColor": "#FDE68A",
            "communityId": "c1"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "not_community_member");
    let (status, work) = send(
        &app,
        "POST",
        "/api/v1/works",
        Some(&u4_token),
        Some(json!({
            "title": "在 c2 发帖",
            "body": "正文",
            "kind": "article",
            "coverColor": "#FDE68A"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{work}");
    assert_eq!(work["communityId"], "c2");

    // admin 不能移除 owner / admin；owner 可以移除 admin
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/members/u1",
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c1/members/u3/role",
        Some(&u1_token),
        Some(json!({ "role": "admin" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/members/u3",
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/members/u3",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, session) = send(&app, "GET", "/api/v1/session", Some(&u3_token), None).await;
    assert_eq!(session["user"]["communityId"], "c2");

    // 不能移除自己；非成员/未知社区 404
    let (status, body) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/members/u1",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request");
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c2/members/u2",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/nope/members/u2",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // 平台 operator 可移除任意社区成员（u4 重新加入 c1，移除其 c2 成员身份 → 主社区切回 c1）
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/join",
        Some(&u4_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c2/members/u4",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, session) = send(&app, "GET", "/api/v1/session", Some(&u4_token), None).await;
    assert_eq!(session["user"]["communityId"], "c1");

    // 主社区成员被移除且无其他已加入社区 → 409 home_community_locked，成员关系保留
    let (new_id, new_token) = common::register(&app, "13800007790", "移除测试").await;
    let (status, body) = send(
        &app,
        "DELETE",
        &format!("/api/v1/communities/c1/members/{new_id}"),
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "home_community_locked");
    let (_, members) = send(&app, "GET", "/api/v1/communities/c1/members", None, None).await;
    assert!(ids(&members).contains(&new_id));
    let (_, session) = send(&app, "GET", "/api/v1/session", Some(&new_token), None).await;
    assert_eq!(session["user"]["communityId"], "c1");
}

#[tokio::test]
#[serial]
async fn owner_transfer_flow() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, u1_token) = common::login(&app, "13800000001").await;
    let (_, u2_token) = common::login(&app, "13800000002").await;
    let (_, u3_token) = common::login(&app, "13800000003").await;
    let (_, u4_token) = common::login(&app, "13800000004").await;

    // 游客 401；普通成员 / admin 不能转让
    let (status, _) = send(
        &app,
        "PUT",
        "/api/v1/communities/c1/owner",
        None,
        Some(json!({ "userId": "u2" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = send(
        &app,
        "PUT",
        "/api/v1/communities/c1/owner",
        Some(&u3_token),
        Some(json!({ "userId": "u2" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c1/members/u2/role",
        Some(&u1_token),
        Some(json!({ "role": "admin" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send(
        &app,
        "PUT",
        "/api/v1/communities/c1/owner",
        Some(&u2_token),
        Some(json!({ "userId": "u3" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // 参数校验：转给自己 400；目标非成员 404；非法 userId 400
    let (status, body) = send(
        &app,
        "PUT",
        "/api/v1/communities/c1/owner",
        Some(&u1_token),
        Some(json!({ "userId": "u1" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request");
    let (status, _) = send(
        &app,
        "PUT",
        "/api/v1/communities/c1/owner",
        Some(&u1_token),
        Some(json!({ "userId": "u999" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = send(
        &app,
        "PUT",
        "/api/v1/communities/c1/owner",
        Some(&u1_token),
        Some(json!({ "userId": "bad\u{0}" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // owner 转让给 u3：新 owner u3，原 owner u1 变 admin
    let (status, member) = send(
        &app,
        "PUT",
        "/api/v1/communities/c1/owner",
        Some(&u1_token),
        Some(json!({ "userId": "u3" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{member}");
    assert_eq!(member["user"]["id"], "u3");
    assert_eq!(member["role"], "owner");
    assert!(member["joinedAt"].is_string());
    let (_, c1_u3) = send(&app, "GET", "/api/v1/communities/c1", Some(&u3_token), None).await;
    assert_eq!(c1_u3["myRole"], "owner");
    let (_, c1_u1) = send(&app, "GET", "/api/v1/communities/c1", Some(&u1_token), None).await;
    assert_eq!(c1_u1["myRole"], "admin");
    let (_, members) = send(&app, "GET", "/api/v1/communities/c1/members", None, None).await;
    let roles: Vec<(&str, &str)> = members
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            (
                m["user"]["id"].as_str().unwrap(),
                m["role"].as_str().unwrap(),
            )
        })
        .collect();
    assert!(roles.contains(&("u3", "owner")));
    assert!(roles.contains(&("u1", "admin")));
    assert!(roles.contains(&("u2", "admin")));
    assert!(roles.contains(&("u4", "member")));
    assert_eq!(roles.iter().filter(|(_, role)| *role == "owner").count(), 1);

    // 新 owner u3 再转让给 u2
    let (status, member) = send(
        &app,
        "PUT",
        "/api/v1/communities/c1/owner",
        Some(&u3_token),
        Some(json!({ "userId": "u2" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(member["user"]["id"], "u2");
    assert_eq!(member["role"], "owner");
    let (_, c1_u2) = send(&app, "GET", "/api/v1/communities/c1", Some(&u2_token), None).await;
    assert_eq!(c1_u2["myRole"], "owner");
    let (_, c1_u3) = send(&app, "GET", "/api/v1/communities/c1", Some(&u3_token), None).await;
    assert_eq!(c1_u3["myRole"], "admin");

    // 平台 operator（u1 非 c2 成员）可转让 c2 给 u4；原 owner u3 降为 admin
    let (status, member) = send(
        &app,
        "PUT",
        "/api/v1/communities/c2/owner",
        Some(&u1_token),
        Some(json!({ "userId": "u4" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{member}");
    assert_eq!(member["user"]["id"], "u4");
    assert_eq!(member["role"], "owner");
    let (_, c2_u4) = send(&app, "GET", "/api/v1/communities/c2", Some(&u4_token), None).await;
    assert_eq!(c2_u4["myRole"], "owner");
    let (_, c2_u3) = send(&app, "GET", "/api/v1/communities/c2", Some(&u3_token), None).await;
    assert_eq!(c2_u3["myRole"], "admin");

    // 目标已是 owner / 非成员 / 未知社区
    let (status, _) = send(
        &app,
        "PUT",
        "/api/v1/communities/c2/owner",
        Some(&u1_token),
        Some(json!({ "userId": "u4" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = send(
        &app,
        "PUT",
        "/api/v1/communities/c2/owner",
        Some(&u1_token),
        Some(json!({ "userId": "u2" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = send(
        &app,
        "PUT",
        "/api/v1/communities/nope/owner",
        Some(&u1_token),
        Some(json!({ "userId": "u2" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
#[serial]
async fn mute_flow() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, u1_token) = common::login(&app, "13800000001").await;
    let (_, u2_token) = common::login(&app, "13800000002").await;
    let (_, u3_token) = common::login(&app, "13800000003").await;
    let (_, u4_token) = common::login(&app, "13800000004").await;

    // 未登录 401；普通成员 403
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/members/u4/mute",
        None,
        Some(json!({ "durationSeconds": 3600 })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/members/u3/mute",
        Some(&u4_token),
        Some(json!({ "durationSeconds": 3600 })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // 参数校验
    for body in [
        json!({ "durationSeconds": 0 }),
        json!({ "durationSeconds": 2592001 }),
        json!({ "durationSeconds": 60, "reason": "字".repeat(201) }),
    ] {
        let (status, _) = send(
            &app,
            "POST",
            "/api/v1/communities/c1/members/u4/mute",
            Some(&u2_token),
            Some(body),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    // 社区 moderator u2 禁言 member u4
    let (status, sanction) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/members/u4/mute",
        Some(&u2_token),
        Some(json!({ "durationSeconds": 3600, "reason": "刷屏" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{sanction}");
    assert_eq!(sanction["communityId"], "c1");
    assert_eq!(sanction["userId"], "u4");
    assert_eq!(sanction["banned"], false);
    assert!(sanction["mutedUntil"].is_string());
    assert!(common::is_iso_utc_millis(
        sanction["mutedUntil"].as_str().unwrap()
    ));
    assert_eq!(sanction["reason"], "刷屏");
    assert!(common::is_iso_utc_millis(
        sanction["createdAt"].as_str().unwrap()
    ));

    // 被禁言：c1 不能发帖 / 评论；c2 不受影响
    let article = |title: &str, community: Option<&str>| {
        let mut body = json!({
            "title": title,
            "body": "正文",
            "kind": "article",
            "coverColor": "#FDE68A"
        });
        if let Some(community) = community {
            body["communityId"] = json!(community);
        }
        body
    };
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/works",
        Some(&u4_token),
        Some(article("禁言中发帖", None)),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "community_muted");
    let (status, work) = send(
        &app,
        "POST",
        "/api/v1/works",
        Some(&u4_token),
        Some(article("c2 可以发", Some("c2"))),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{work}");
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/works/a1/comments",
        Some(&u4_token),
        Some(json!({ "body": "禁言中评论" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "community_muted");
    let (status, comment) = send(
        &app,
        "POST",
        "/api/v1/works/b1/comments",
        Some(&u4_token),
        Some(json!({ "body": "c2 可以评论" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{comment}");

    // 权限层级：moderator 不能禁言 admin；admin 不能禁言 admin；owner 可以
    let (status, _) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c1/members/u3/role",
        Some(&u1_token),
        Some(json!({ "role": "admin" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/members/u3/mute",
        Some(&u2_token),
        Some(json!({ "durationSeconds": 60 })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c1/members/u2/role",
        Some(&u1_token),
        Some(json!({ "role": "admin" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/members/u3/mute",
        Some(&u2_token),
        Some(json!({ "durationSeconds": 60 })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, muted_admin) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/members/u3/mute",
        Some(&u1_token),
        Some(json!({ "durationSeconds": 60, "reason": "测试" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{muted_admin}");
    assert_eq!(muted_admin["userId"], "u3");
    // admin 可以解除禁言
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/members/u3/mute",
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // 不能禁言自己 / 非成员 / 未知社区
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/members/u1/mute",
        Some(&u1_token),
        Some(json!({ "durationSeconds": 60 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/members/u999/mute",
        Some(&u1_token),
        Some(json!({ "durationSeconds": 60 })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/nope/members/u4/mute",
        Some(&u1_token),
        Some(json!({ "durationSeconds": 60 })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // 解除禁言：游客 401；普通成员 403；moderator 204；重复 404
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/members/u4/mute",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/members/u4/mute",
        Some(&u4_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // u2 已是 admin，可解除 u4 禁言
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/members/u4/mute",
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/members/u4/mute",
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // 解除后恢复发帖与评论
    let (status, work) = send(
        &app,
        "POST",
        "/api/v1/works",
        Some(&u4_token),
        Some(article("解除禁言后发帖", None)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{work}");
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/works/a1/comments",
        Some(&u4_token),
        Some(json!({ "body": "解除禁言后评论" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // 撤掉管理员后 moderator 再禁言普通成员仍允许（权限复核）
    let (_, _) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c1/members/u2/role",
        Some(&u1_token),
        Some(json!({ "role": "moderator" })),
    )
    .await;
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/members/u4/mute",
        Some(&u2_token),
        Some(json!({ "durationSeconds": 60 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let _ = u3_token;
}

#[tokio::test]
#[serial]
async fn ban_flow() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, u1_token) = common::login(&app, "13800000001").await;
    let (_, u2_token) = common::login(&app, "13800000002").await;
    let (_, u3_token) = common::login(&app, "13800000003").await;
    let (_, u4_token) = common::login(&app, "13800000004").await;

    // 未登录 401；社区 moderator 无权封禁
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/bans",
        None,
        Some(json!({ "userId": "u4" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/bans",
        Some(&u2_token),
        Some(json!({ "userId": "u4" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // 升 u2 为 admin 后封禁 u4（主社区切到 c2）
    let (status, _) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c1/members/u2/role",
        Some(&u1_token),
        Some(json!({ "role": "admin" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, sanction) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/bans",
        Some(&u2_token),
        Some(json!({ "userId": "u4", "reason": "广告" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{sanction}");
    assert_eq!(sanction["communityId"], "c1");
    assert_eq!(sanction["userId"], "u4");
    assert_eq!(sanction["banned"], true);
    assert!(sanction["mutedUntil"].is_null());
    assert_eq!(sanction["reason"], "广告");
    assert!(common::is_iso_utc_millis(
        sanction["createdAt"].as_str().unwrap()
    ));

    let (_, members) = send(&app, "GET", "/api/v1/communities/c1/members", None, None).await;
    assert_eq!(ids(&members), ["u1", "u2", "u3"]);
    let (_, session) = send(&app, "GET", "/api/v1/session", Some(&u4_token), None).await;
    assert_eq!(session["user"]["communityId"], "c2");

    // 被封禁：不能重新加入 c1、不能在 c1 发帖/评论；c2 不受影响
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/join",
        Some(&u4_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "community_banned");
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/works",
        Some(&u4_token),
        Some(json!({
            "title": "封禁中发帖",
            "body": "正文",
            "kind": "article",
            "coverColor": "#FDE68A",
            "communityId": "c1"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "community_banned");
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/works/a1/comments",
        Some(&u4_token),
        Some(json!({ "body": "封禁中评论" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "community_banned");
    let (status, work) = send(
        &app,
        "POST",
        "/api/v1/works",
        Some(&u4_token),
        Some(json!({
            "title": "c2 正常发帖",
            "body": "正文",
            "kind": "article",
            "coverColor": "#FDE68A"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{work}");
    assert_eq!(work["communityId"], "c2");

    // 封禁权限与校验
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/bans",
        Some(&u2_token),
        Some(json!({ "userId": "u1" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c1/members/u3/role",
        Some(&u1_token),
        Some(json!({ "role": "admin" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/bans",
        Some(&u2_token),
        Some(json!({ "userId": "u3" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, banned_admin) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/bans",
        Some(&u1_token),
        Some(json!({ "userId": "u3", "reason": "违规" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{banned_admin}");
    assert_eq!(banned_admin["userId"], "u3");
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/bans",
        Some(&u1_token),
        Some(json!({ "userId": "u3" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request");
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/bans",
        Some(&u1_token),
        Some(json!({ "userId": "u999" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/bans",
        Some(&u1_token),
        Some(json!({ "userId": "u1" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/bans",
        Some(&u1_token),
        Some(json!({ "userId": "bad\u{0}" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/nope/bans",
        Some(&u1_token),
        Some(json!({ "userId": "u4" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // 主社区member且无其他社区 → 409 home_community_locked（成员关系保留）
    let (new_id, _) = common::register(&app, "13800007792", "封禁测试").await;
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/bans",
        Some(&u1_token),
        Some(json!({ "userId": new_id })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "home_community_locked");
    let (_, members) = send(&app, "GET", "/api/v1/communities/c1/members", None, None).await;
    assert!(ids(&members).contains(&new_id));

    // 平台 operator 可封禁其他社区成员（u2 加入 c2 后被 u1 封禁；主社区 c1 不变）
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c2/join",
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, sanction) = send(
        &app,
        "POST",
        "/api/v1/communities/c2/bans",
        Some(&u1_token),
        Some(json!({ "userId": "u2", "reason": "测试" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{sanction}");
    assert_eq!(sanction["communityId"], "c2");
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/works",
        Some(&u2_token),
        Some(json!({
            "title": "c2 被封禁",
            "body": "正文",
            "kind": "article",
            "coverColor": "#FDE68A",
            "communityId": "c2"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "community_banned");

    // 解封：游客 401；无权限 403；admin 解封 u4 → 204；重复 404；解封后可重新加入并发帖
    let (status, _) = send(&app, "DELETE", "/api/v1/communities/c1/bans/u4", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/bans/u4",
        Some(&u3_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/bans/u4",
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/bans/u4",
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/bans/u2",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/join",
        Some(&u4_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, work) = send(
        &app,
        "POST",
        "/api/v1/works",
        Some(&u4_token),
        Some(json!({
            "title": "解封后发帖",
            "body": "正文",
            "kind": "article",
            "coverColor": "#FDE68A",
            "communityId": "c1"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{work}");

    // 平台 operator 解封其他社区（u2 从 c2 解封后可重新加入）
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c2/bans/u2",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c2/join",
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
#[serial]
async fn stats_and_activity_filter() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    // 社区统计（公开）
    let (status, c1) = send(&app, "GET", "/api/v1/communities/c1/stats", None, None).await;
    assert_eq!(status, StatusCode::OK, "{c1}");
    assert_eq!(c1["communityId"], "c1");
    assert_eq!(c1["memberCount"], 4);
    assert_eq!(c1["workCount"], 5);
    assert_eq!(c1["totalViews"], 500);
    assert_eq!(c1["totalUniqueViews"], 350);
    assert_eq!(c1["totalSaves"], 6);
    assert_eq!(c1["totalLikes"], 10);
    assert_eq!(c1["commentCount"], 4);
    assert_eq!(c1["newMembers7d"], 4);
    assert_eq!(c1["newWorks7d"], 5);

    let (status, c2) = send(&app, "GET", "/api/v1/communities/c2/stats", None, None).await;
    assert_eq!(status, StatusCode::OK, "{c2}");
    assert_eq!(c2["communityId"], "c2");
    assert_eq!(c2["memberCount"], 2);
    assert_eq!(c2["workCount"], 2);
    assert_eq!(c2["totalViews"], 35);
    assert_eq!(c2["totalUniqueViews"], 20);
    assert_eq!(c2["totalSaves"], 0);
    assert_eq!(c2["totalLikes"], 0);
    assert_eq!(c2["commentCount"], 0);
    assert_eq!(c2["newMembers7d"], 2);
    assert_eq!(c2["newWorks7d"], 2);

    let (status, _) = send(&app, "GET", "/api/v1/communities/nope/stats", None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // 动态按社区过滤：u1 与 u3 建立双向连接（feel + want）
    let (_, u1_token) = common::login(&app, "13800000001").await;
    let (_, u3_token) = common::login(&app, "13800000003").await;
    let (_, _) = send(
        &app,
        "POST",
        "/api/v1/users/u3/reactions",
        Some(&u1_token),
        Some(json!({ "kind": "feel" })),
    )
    .await;
    let (status, reaction) = send(
        &app,
        "POST",
        "/api/v1/users/u1/reactions",
        Some(&u3_token),
        Some(json!({ "kind": "want" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reaction}");
    assert_eq!(reaction["connected"], true);

    let event_ids = |body: &Value| -> Vec<String> {
        body.as_array()
            .unwrap()
            .iter()
            .map(|event| event["id"].as_str().unwrap().to_owned())
            .collect()
    };

    let (status, all) = send(&app, "GET", "/api/v1/activity", Some(&u1_token), None).await;
    assert_eq!(status, StatusCode::OK);
    let all_ids = event_ids(&all);
    assert!(all_ids.contains(&"article:v1".to_owned()), "{all_ids:?}");
    assert!(all_ids.contains(&"article:b1".to_owned()), "{all_ids:?}");

    let (status, c2_feed) = send(
        &app,
        "GET",
        "/api/v1/activity?communityId=c2",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{c2_feed}");
    let c2_ids = event_ids(&c2_feed);
    assert!(c2_ids.contains(&"article:b1".to_owned()), "{c2_ids:?}");
    assert!(!c2_ids.contains(&"article:v1".to_owned()), "{c2_ids:?}");
    assert!(
        c2_ids
            .iter()
            .all(|id| id == "article:b1" || id.starts_with("badge:")),
        "{c2_ids:?}"
    );

    let (_, c1_feed) = send(
        &app,
        "GET",
        "/api/v1/activity?communityId=c1",
        Some(&u1_token),
        None,
    )
    .await;
    let c1_ids = event_ids(&c1_feed);
    assert!(c1_ids.contains(&"article:v1".to_owned()), "{c1_ids:?}");
    assert!(!c1_ids.contains(&"article:b1".to_owned()), "{c1_ids:?}");

    let (status, none) = send(
        &app,
        "GET",
        "/api/v1/activity?communityId=nope",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(none.as_array().unwrap().len(), 0);

    let (status, body) = send(
        &app,
        "GET",
        "/api/v1/activity?communityId=bad%00",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request");

    // 结合分页：过滤后仍可 keyset 分页
    let (_, first) = send(
        &app,
        "GET",
        "/api/v1/activity?communityId=c2&limit=1",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(first.as_array().unwrap().len(), 1);
    let first_id = first[0]["id"].as_str().unwrap();
    let (_, second) = send(
        &app,
        "GET",
        &format!("/api/v1/activity?communityId=c2&limit=1&cursor={first_id}"),
        Some(&u1_token),
        None,
    )
    .await;
    let second_ids = event_ids(&second);
    assert!(!second_ids.contains(&first_id.to_owned()));
}

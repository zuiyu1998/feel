//! 社区维度集成测试（契约 v5.0）：社区详情/成员/加入退出/角色、社区内容隔离与归属、回答同社区。

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use common::{send, setup};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use serial_test::serial;
use tower::ServiceExt;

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

async fn import(
    app: &axum::Router,
    token: &str,
    content: &str,
    community_id: Option<&str>,
) -> (StatusCode, Value) {
    const BOUNDARY: &str = "COMMUNITY-IMPORT-BOUNDARY";
    let mut body = Vec::new();
    body.extend_from_slice(
        format!(
            "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.md\"\r\nContent-Type: text/markdown\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(content.as_bytes());
    body.extend_from_slice(b"\r\n");
    if let Some(community_id) = community_id {
        body.extend_from_slice(
            format!(
                "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"communityId\"\r\n\r\n{community_id}\r\n"
            )
            .as_bytes(),
        );
    }
    body.extend_from_slice(format!("--{BOUNDARY}--\r\n").as_bytes());
    let request = Request::builder()
        .method("POST")
        .uri("/api/v1/works/import")
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={BOUNDARY}"),
        )
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::from(body))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let value = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    };
    (status, value)
}

#[tokio::test]
#[serial]
async fn community_detail_and_members() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    // 社区详情（游客）
    let (status, c1) = send(&app, "GET", "/api/v1/communities/c1", None, None).await;
    assert_eq!(status, StatusCode::OK, "{c1}");
    assert_eq!(c1["name"], "Feel 社区");
    assert_eq!(c1["status"], "active");
    assert_eq!(c1["memberCount"], 4);
    assert_eq!(c1["workCount"], 5);
    assert_eq!(c1["joined"], false);
    assert!(c1["myRole"].is_null());
    assert!(!c1["description"].as_str().unwrap().is_empty());
    assert!(!c1["rules"].as_str().unwrap().is_empty());
    assert!(common::is_iso_utc_millis(c1["createdAt"].as_str().unwrap()));

    let (_, c2) = send(&app, "GET", "/api/v1/communities/c2", None, None).await;
    assert_eq!(c2["name"], "城市漫步");
    assert_eq!(c2["memberCount"], 2);
    assert_eq!(c2["workCount"], 2);

    let (status, body) = send(&app, "GET", "/api/v1/communities/nope", None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["code"], "not_found");

    // c1 成员：按最近活跃倒序，含角色与加入时间
    let (status, members) = send(&app, "GET", "/api/v1/communities/c1/members", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(ids(&members), ["u1", "u2", "u3", "u4"]);
    let roles: Vec<&str> = members
        .as_array()
        .unwrap()
        .iter()
        .map(|member| member["role"].as_str().unwrap())
        .collect();
    assert_eq!(roles, ["owner", "moderator", "member", "member"]);
    for member in members.as_array().unwrap() {
        assert!(member["joinedAt"].is_string());
        assert!(common::is_iso_utc_millis(
            member["joinedAt"].as_str().unwrap()
        ));
        assert!(member["user"]["nickname"].is_string());
        assert!(member["badgeCount"].is_number());
    }

    // c2 成员：u3 owner、u4 member
    let (_, c2_members) = send(&app, "GET", "/api/v1/communities/c2/members", None, None).await;
    assert_eq!(ids(&c2_members), ["u3", "u4"]);
    assert_eq!(c2_members[0]["role"], "owner");
    assert_eq!(c2_members[1]["role"], "member");

    // 角色筛选 / 昵称搜索
    let (_, owners) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/members?role=owner",
        None,
        None,
    )
    .await;
    assert_eq!(ids(&owners), ["u1"]);
    let (_, mods) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/members?role=moderator",
        None,
        None,
    )
    .await;
    assert_eq!(ids(&mods), ["u2"]);
    let (_, admins) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/members?role=admin",
        None,
        None,
    )
    .await;
    assert_eq!(admins.as_array().unwrap().len(), 0);
    // q=林（%E6%9E%97）
    let (_, searched) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/members?q=%E6%9E%97",
        None,
        None,
    )
    .await;
    assert_eq!(ids(&searched), ["u1"]);

    // keyset 分页
    let (_, first) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/members?limit=2",
        None,
        None,
    )
    .await;
    assert_eq!(ids(&first), ["u1", "u2"]);
    let (_, second) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/members?limit=2&cursor=u2",
        None,
        None,
    )
    .await;
    assert_eq!(ids(&second), ["u3", "u4"]);
    let (_, empty) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/members?cursor=u_nope",
        None,
        None,
    )
    .await;
    assert_eq!(empty.as_array().unwrap().len(), 0);

    // 参数校验
    let (status, body) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/members?role=boss",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request");
    let long_q = format!("/api/v1/communities/c1/members?q={}", "a".repeat(51));
    let (status, _) = send(&app, "GET", &long_q, None, None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = send(&app, "GET", "/api/v1/communities/nope/members", None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // 登录后的 joined / myRole
    let (_, u1_token) = common::login(&app, "13800000001").await;
    let (_, c1) = send(&app, "GET", "/api/v1/communities/c1", Some(&u1_token), None).await;
    assert_eq!(c1["joined"], true);
    assert_eq!(c1["myRole"], "owner");
    let (_, c2) = send(&app, "GET", "/api/v1/communities/c2", Some(&u1_token), None).await;
    assert_eq!(c2["joined"], false);
    assert!(c2["myRole"].is_null());

    let (_, u3_token) = common::login(&app, "13800000003").await;
    let (_, c2) = send(&app, "GET", "/api/v1/communities/c2", Some(&u3_token), None).await;
    assert_eq!(c2["joined"], true);
    assert_eq!(c2["myRole"], "owner");

    // 旧别名 /community/members：主社区，登录后排除自己（含角色/加入时间；顺序按最近活跃）
    let (_, guests) = send(&app, "GET", "/api/v1/community/members", None, None).await;
    let mut guest_ids = ids(&guests);
    guest_ids.sort();
    assert_eq!(guest_ids, ["u1", "u2", "u3", "u4"]);
    let u1_member = guests
        .as_array()
        .unwrap()
        .iter()
        .find(|member| member["user"]["id"] == "u1")
        .unwrap();
    assert_eq!(u1_member["role"], "owner");
    let (_, mine) = send(
        &app,
        "GET",
        "/api/v1/community/members",
        Some(&u1_token),
        None,
    )
    .await;
    let mut mine_ids = ids(&mine);
    mine_ids.sort();
    assert_eq!(mine_ids, ["u2", "u3", "u4"]);
}

#[tokio::test]
#[serial]
async fn join_leave_and_my_communities() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, u1_token) = common::login(&app, "13800000001").await;

    // 未登录 → 401；未知社区 → 404
    let (status, _) = send(&app, "POST", "/api/v1/communities/c2/join", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/nope/join",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // 加入 c2（幂等）
    let (status, membership) = send(
        &app,
        "POST",
        "/api/v1/communities/c2/join",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{membership}");
    assert_eq!(membership["communityId"], "c2");
    assert_eq!(membership["role"], "member");
    assert!(membership["joinedAt"].is_string());
    let (status, again) = send(
        &app,
        "POST",
        "/api/v1/communities/c2/join",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(again["role"], "member");

    // 我的社区：c2（新加入）+ c1，含角色
    let (_, mine) = send(&app, "GET", "/api/v1/me/communities", Some(&u1_token), None).await;
    let mine_ids = ids(&mine);
    assert_eq!(mine_ids.len(), 2);
    assert!(mine_ids.contains(&"c1".to_owned()));
    assert!(mine_ids.contains(&"c2".to_owned()));
    let c2_role = mine
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["community"]["id"] == "c2")
        .unwrap()["role"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(c2_role, "member");
    let c1_item = mine
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["community"]["id"] == "c1")
        .unwrap();
    assert_eq!(c1_item["role"], "owner");
    assert_eq!(c1_item["community"]["joined"], true);
    assert_eq!(c1_item["community"]["myRole"], "owner");

    // 成员数变化
    let (_, c2) = send(&app, "GET", "/api/v1/communities/c2", Some(&u1_token), None).await;
    assert_eq!(c2["memberCount"], 3);
    assert_eq!(c2["joined"], true);
    assert_eq!(c2["myRole"], "member");

    // 退出 c2 → 204，再退出 404
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c2/join",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, c2) = send(&app, "GET", "/api/v1/communities/c2", Some(&u1_token), None).await;
    assert_eq!(c2["joined"], false);
    assert_eq!(c2["memberCount"], 2);
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c2/join",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // owner 不能直接退出
    let (status, body) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/join",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "owner_cannot_leave");
    let (_, c1) = send(&app, "GET", "/api/v1/communities/c1", Some(&u1_token), None).await;
    assert_eq!(c1["joined"], true);

    // 新注册用户自动加入 c1；只有主社区时不能退出；加入 c2 后退出 c1 会切换主社区
    let (_, token) = common::register(&app, "13800007790", "新社区用户").await;
    let (_, mines) = send(&app, "GET", "/api/v1/me/communities", Some(&token), None).await;
    assert_eq!(ids(&mines), ["c1"]);
    let (status, body) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/join",
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "home_community_locked");

    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c2/join",
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/join",
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, session) = send(&app, "GET", "/api/v1/session", Some(&token), None).await;
    assert_eq!(session["user"]["communityId"], "c2");
    let (_, c1) = send(&app, "GET", "/api/v1/communities/c1", Some(&token), None).await;
    assert_eq!(c1["joined"], false);

    // 默认发帖社区随主社区切换为 c2
    let (status, work) = send(
        &app,
        "POST",
        "/api/v1/works",
        Some(&token),
        Some(json!({
            "title": "切换后默认发帖",
            "body": "正文",
            "kind": "article",
            "coverColor": "#FDE68A"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{work}");
    assert_eq!(work["communityId"], "c2");
    let (status, _) = send(
        &app,
        "POST",
        &format!("/api/v1/works/{}/publish", work["id"].as_str().unwrap()),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, c2_works) = send(&app, "GET", "/api/v1/communities/c2/works", None, None).await;
    assert!(c2_works.to_string().contains(work["id"].as_str().unwrap()));
    let (_, c1_works) = send(&app, "GET", "/api/v1/communities/c1/works", None, None).await;
    assert!(!c1_works.to_string().contains(work["id"].as_str().unwrap()));

    // 旧别名 /community/works 跟随主社区（新用户主社区 c2）
    let (_, legacy) = send(&app, "GET", "/api/v1/community/works", Some(&token), None).await;
    let legacy_ids = ids(&legacy);
    assert!(legacy_ids.contains(&work["id"].as_str().unwrap().to_owned()));
    assert!(!legacy_ids.contains(&"a1".to_owned()));
}

#[tokio::test]
#[serial]
async fn community_role_management() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, u1_token) = common::login(&app, "13800000001").await; // operator + c1 owner
    let (_, u2_token) = common::login(&app, "13800000002").await; // c1 moderator
    let (_, u3_token) = common::login(&app, "13800000003").await; // c1 member + c2 owner
    let (_, u4_token) = common::login(&app, "13800000004").await; // c1/c2 member

    // 未登录 → 401
    let (status, _) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c1/members/u3/role",
        None,
        Some(json!({ "role": "moderator" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // owner 任命 u3 为 moderator
    let (status, member) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c1/members/u3/role",
        Some(&u1_token),
        Some(json!({ "role": "moderator" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{member}");
    assert_eq!(member["user"]["id"], "u3");
    assert_eq!(member["role"], "moderator");
    assert!(member["joinedAt"].is_string());
    let (_, mods) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/members?role=moderator",
        None,
        None,
    )
    .await;
    assert_eq!(ids(&mods), ["u2", "u3"]);

    // 降回 member，再把 u2 升为 admin
    let (status, member) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c1/members/u3/role",
        Some(&u1_token),
        Some(json!({ "role": "member" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(member["role"], "member");
    let (status, member) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c1/members/u2/role",
        Some(&u1_token),
        Some(json!({ "role": "admin" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(member["role"], "admin");

    // admin 可管理 member/moderator，但不能任命 admin、不能碰 owner
    let (status, _) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c1/members/u3/role",
        Some(&u2_token),
        Some(json!({ "role": "moderator" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c1/members/u3/role",
        Some(&u2_token),
        Some(json!({ "role": "admin" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "forbidden");
    let (status, _) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c1/members/u1/role",
        Some(&u2_token),
        Some(json!({ "role": "member" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // admin 不能改自己（先返回 400 不能修改自己）；普通成员无权管理
    let (status, body) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c1/members/u2/role",
        Some(&u2_token),
        Some(json!({ "role": "member" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request");
    let (status, body) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c1/members/u3/role",
        Some(&u4_token),
        Some(json!({ "role": "member" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "forbidden");

    // owner 不能设置 owner、不能修改自己；目标非成员 404
    let (status, body) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c1/members/u4/role",
        Some(&u1_token),
        Some(json!({ "role": "owner" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request");
    let (status, _) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c1/members/u1/role",
        Some(&u1_token),
        Some(json!({ "role": "admin" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c1/members/u999/role",
        Some(&u1_token),
        Some(json!({ "role": "member" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, body) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c1/members/u4/role",
        Some(&u1_token),
        Some(json!({ "role": "boss" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request");

    // 平台 operator 可管理任意社区（u1 不是 c2 成员）：u4 升为 moderator
    let (status, member) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c2/members/u4/role",
        Some(&u1_token),
        Some(json!({ "role": "moderator" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{member}");
    assert_eq!(member["role"], "moderator");
    // 但 owner 仍不可被修改
    let (status, _) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c2/members/u3/role",
        Some(&u1_token),
        Some(json!({ "role": "member" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // 非成员作目标 → 404
    let (status, _) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c2/members/u2/role",
        Some(&u1_token),
        Some(json!({ "role": "member" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // c2 的 owner（u3）作为普通社区 owner 可任命 moderator
    let (status, _) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c2/members/u4/role",
        Some(&u3_token),
        Some(json!({ "role": "moderator" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // 参数校验：非法 id 字符（路径仍可路由）
    let (status, _) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c1/members/.bad/role",
        Some(&u1_token),
        Some(json!({ "role": "member" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
#[serial]
async fn community_works_filters_and_isolation() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    // c1 作品：仅 c1，按发布时间倒序
    let (status, c1_works) = send(&app, "GET", "/api/v1/communities/c1/works", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(ids(&c1_works), ["a1", "v2", "a2", "v1", "a3"]);
    assert!(!c1_works.to_string().contains("b1"));

    // kind 筛选
    let (_, articles) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/works?kind=article",
        None,
        None,
    )
    .await;
    assert_eq!(ids(&articles), ["a1", "a2", "a3"]);
    let (_, videos) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/works?kind=video",
        None,
        None,
    )
    .await;
    assert_eq!(ids(&videos), ["v2", "v1"]);
    let (_, questions) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/works?kind=question",
        None,
        None,
    )
    .await;
    assert_eq!(questions.as_array().unwrap().len(), 0);

    // c2 作品
    let (_, c2_works) = send(&app, "GET", "/api/v1/communities/c2/works", None, None).await;
    assert_eq!(ids(&c2_works), ["b1", "b2"]);
    let (_, c2_questions) = send(
        &app,
        "GET",
        "/api/v1/communities/c2/works?kind=question",
        None,
        None,
    )
    .await;
    assert_eq!(ids(&c2_questions), ["b2"]);
    let (_, c2_articles) = send(
        &app,
        "GET",
        "/api/v1/communities/c2/works?kind=article",
        None,
        None,
    )
    .await;
    assert_eq!(ids(&c2_articles), ["b1"]);

    // 分页与非法参数
    let (_, page1) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/works?limit=2",
        None,
        None,
    )
    .await;
    assert_eq!(ids(&page1), ["a1", "v2"]);
    let (_, page2) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/works?limit=2&cursor=v2",
        None,
        None,
    )
    .await;
    assert_eq!(ids(&page2), ["a2", "v1"]);
    let (status, body) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/works?kind=boss",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request");
    let (status, _) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/works?limit=51",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = send(&app, "GET", "/api/v1/communities/nope/works", None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // 推荐：按社区隔离 + limit
    let (status, c1_rec) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/works/recommended",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let c1_rec_ids = ids(&c1_rec);
    assert_eq!(c1_rec_ids.len(), 5);
    assert!(!c1_rec_ids.contains(&"b1".to_owned()));
    assert_eq!(c1_rec_ids[0], "v2", "155 分最高");
    let (_, c2_rec) = send(
        &app,
        "GET",
        "/api/v1/communities/c2/works/recommended",
        None,
        None,
    )
    .await;
    assert_eq!(ids(&c2_rec), ["b1", "b2"]);
    let (_, c2_rec_one) = send(
        &app,
        "GET",
        "/api/v1/communities/c2/works/recommended?limit=1",
        None,
        None,
    )
    .await;
    assert_eq!(ids(&c2_rec_one), ["b1"]);
    let (status, _) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/works/recommended?limit=0",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = send(
        &app,
        "GET",
        "/api/v1/communities/nope/works/recommended",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
#[serial]
async fn creating_work_requires_membership_and_answers_same_community() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, u2_token) = common::login(&app, "13800000002").await; // 仅 c1
    let (_, u3_token) = common::login(&app, "13800000003").await; // c1 + c2
    let (_, u4_token) = common::login(&app, "13800000004").await; // c1 + c2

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

    // 非成员发到 c2 → 403；未知社区 → 404
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/works",
        Some(&u2_token),
        Some(article("越权发帖", Some("c2"))),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "not_community_member");
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/works",
        Some(&u2_token),
        Some(article("未知社区", Some("c_nope"))),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/works",
        Some(&u2_token),
        Some(article("非法社区", Some("bad\u{0}"))),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request");

    // 缺省归属主社区 c1
    let (status, work) = send(
        &app,
        "POST",
        "/api/v1/works",
        Some(&u2_token),
        Some(article("默认主社区", None)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{work}");
    assert_eq!(work["communityId"], "c1");

    // u2 加入 c2 后可发到 c2，详情/列表按社区隔离
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c2/join",
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, work_c2) = send(
        &app,
        "POST",
        "/api/v1/works",
        Some(&u2_token),
        Some(article("发到 c2", Some("c2"))),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{work_c2}");
    assert_eq!(work_c2["communityId"], "c2");
    let work_c2_id = work_c2["id"].as_str().unwrap().to_owned();
    let (status, _) = send(
        &app,
        "POST",
        &format!("/api/v1/works/{work_c2_id}/publish"),
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, detail) = send(
        &app,
        "GET",
        &format!("/api/v1/works/{work_c2_id}"),
        None,
        None,
    )
    .await;
    assert_eq!(detail["article"]["communityId"], "c2");
    assert_eq!(detail["communityName"], "城市漫步");
    let (_, c2_works) = send(&app, "GET", "/api/v1/communities/c2/works", None, None).await;
    assert!(ids(&c2_works).contains(&work_c2_id));
    let (_, c1_works) = send(&app, "GET", "/api/v1/communities/c1/works", None, None).await;
    assert!(!ids(&c1_works).contains(&work_c2_id));

    // 导入：communityId 归属 / 成员校验 / 缺省主社区
    let (status, imported) = import(&app, &u3_token, "# 导入到 c2\n\n正文", Some("c2")).await;
    assert_eq!(status, StatusCode::CREATED, "{imported}");
    assert_eq!(imported["communityId"], "c2");
    let (status, imported_default) = import(&app, &u3_token, "# 导入默认社区\n\n正文", None).await;
    assert_eq!(status, StatusCode::CREATED, "{imported_default}");
    assert_eq!(imported_default["communityId"], "c1");
    let (status, body) = import(&app, &u2_token, "# 越权导入\n\n正文", Some("nope")).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");

    // 跨社区回答：问题在 c2，默认（c1）回答 → 400；显式 c2 → 201
    let (status, question) = send(
        &app,
        "POST",
        "/api/v1/works",
        Some(&u3_token),
        Some(json!({
            "title": "c2 的问题",
            "body": "正文",
            "kind": "question",
            "coverColor": "#FDE68A",
            "communityId": "c2"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{question}");
    let question_id = question["id"].as_str().unwrap().to_owned();
    let (status, _) = send(
        &app,
        "POST",
        &format!("/api/v1/works/{question_id}/publish"),
        Some(&u3_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // u4 主社区是 c1：缺省回答到 c1 → 400 同社区校验
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/works",
        Some(&u4_token),
        Some(json!({
            "title": "跨社区回答",
            "body": "正文",
            "kind": "answer",
            "coverColor": "#FDE68A",
            "questionId": question_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request");

    // 显式 communityId=c2 可回答
    let (status, answer) = send(
        &app,
        "POST",
        "/api/v1/works",
        Some(&u4_token),
        Some(json!({
            "title": "同社区回答",
            "body": "正文",
            "kind": "answer",
            "coverColor": "#FDE68A",
            "questionId": question_id,
            "communityId": "c2"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{answer}");
    assert_eq!(answer["communityId"], "c2");
    assert_eq!(answer["questionId"], question_id);

    // 即使问题在 c1，只要回答声明 c2 也按社区不一致拒绝
    let (_, q_c1) = send(
        &app,
        "POST",
        "/api/v1/works",
        Some(&u3_token),
        Some(json!({
            "title": "c1 的问题",
            "body": "正文",
            "kind": "question",
            "coverColor": "#FDE68A"
        })),
    )
    .await;
    let q_c1_id = q_c1["id"].as_str().unwrap().to_owned();
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/works",
        Some(&u3_token),
        Some(json!({
            "title": "回答到 c2",
            "body": "正文",
            "kind": "answer",
            "coverColor": "#FDE68A",
            "questionId": q_c1_id,
            "communityId": "c2"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request");
}

#[tokio::test]
#[serial]
async fn account_deletion_cleans_memberships_and_transfers_owner() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    // u4 注销：c1/c2 成员列表移除
    let (_, u4_token) = common::login(&app, "13800000004").await;
    let (status, _) = send(&app, "DELETE", "/api/v1/me", Some(&u4_token), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, c1_members) = send(&app, "GET", "/api/v1/communities/c1/members", None, None).await;
    assert_eq!(ids(&c1_members), ["u1", "u2", "u3"]);
    let (_, c2_members) = send(&app, "GET", "/api/v1/communities/c2/members", None, None).await;
    assert_eq!(ids(&c2_members), ["u3"]);
    let (_, c1) = send(&app, "GET", "/api/v1/communities/c1", None, None).await;
    assert_eq!(c1["memberCount"], 3);
    assert_eq!(c1["workCount"], 4, "u4 的 v2 已软删除");

    // u1（c1 owner）注销：owner 转给最早加入的其他成员 u2
    let (_, u1_token) = common::login(&app, "13800000001").await;
    let (status, _) = send(&app, "DELETE", "/api/v1/me", Some(&u1_token), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, c1_members) = send(&app, "GET", "/api/v1/communities/c1/members", None, None).await;
    assert_eq!(ids(&c1_members), ["u2", "u3"]);
    assert_eq!(c1_members[0]["role"], "owner");
    assert_eq!(c1_members[1]["role"], "member");
    let (_, c1) = send(&app, "GET", "/api/v1/communities/c1", None, None).await;
    assert_eq!(c1["memberCount"], 2);
}

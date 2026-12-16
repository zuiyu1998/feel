//! 社区迭代 2 集成测试（契约 v5.1）：社区列表/创建/编辑、公告、置顶与 feed、举报按社区审核。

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
                .or_else(|| item["community"]["id"].as_str())
                .or_else(|| item["workId"].as_str())
                .unwrap_or_else(|| panic!("no id in {item}"))
                .to_owned()
        })
        .collect()
}

async fn create_announcement(
    app: &axum::Router,
    token: &str,
    community_id: &str,
    body: Value,
) -> (StatusCode, Value) {
    send(
        app,
        "POST",
        &format!("/api/v1/communities/{community_id}/announcements"),
        Some(token),
        Some(body),
    )
    .await
}

#[tokio::test]
#[serial]
async fn community_list_create_and_update() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    // 列表（游客）：c1/c2，按创建时间倒序（同事务时间戳时 id 倒序）
    let (status, list) = send(&app, "GET", "/api/v1/communities", None, None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    let mut list_ids = ids(&list);
    list_ids.sort();
    assert_eq!(list_ids, ["c1", "c2"]);
    assert_eq!(list.as_array().unwrap()[0]["joined"], false);

    // 名称搜索（大小写不敏感）
    let (_, found) = send(
        &app,
        "GET",
        "/api/v1/communities?q=%E5%9F%8E%E5%B8%82",
        None,
        None,
    )
    .await;
    assert_eq!(ids(&found), ["c2"]);
    let (_, found) = send(&app, "GET", "/api/v1/communities?q=feel", None, None).await;
    assert_eq!(ids(&found), ["c1"]);

    // 分页
    let (_, page1) = send(&app, "GET", "/api/v1/communities?limit=1", None, None).await;
    assert_eq!(page1.as_array().unwrap().len(), 1);
    let first_id = page1[0]["id"].as_str().unwrap();
    let (_, page2) = send(
        &app,
        "GET",
        &format!("/api/v1/communities?limit=1&cursor={first_id}"),
        None,
        None,
    )
    .await;
    assert_eq!(page2.as_array().unwrap().len(), 1);
    assert_ne!(page2[0]["id"], page1[0]["id"]);
    let (_, empty) = send(&app, "GET", "/api/v1/communities?cursor=c_nope", None, None).await;
    assert_eq!(empty.as_array().unwrap().len(), 0);
    let long_q = format!("/api/v1/communities?q={}", "a".repeat(51));
    let (status, _) = send(&app, "GET", &long_q, None, None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // 创建社区：未登录 401
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities",
        None,
        Some(json!({ "name": "摄影小组" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (_, u1_token) = common::login(&app, "13800000001").await;
    let (_, u2_token) = common::login(&app, "13800000002").await;

    // 参数校验
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/communities",
        Some(&u2_token),
        Some(json!({ "name": "a" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request");
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities",
        Some(&u2_token),
        Some(json!({ "name": "长".repeat(21) })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities",
        Some(&u2_token),
        Some(json!({ "name": "摄影小组", "avatarColor": "#000000" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities",
        Some(&u2_token),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // u2 创建社区
    let (status, created) = send(
        &app,
        "POST",
        "/api/v1/communities",
        Some(&u2_token),
        Some(json!({
            "name": "摄影小组",
            "description": "一起拍照",
            "avatarColor": "#8B5CF6",
            "rules": "只发原创照片"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["name"], "摄影小组");
    assert_eq!(created["description"], "一起拍照");
    assert_eq!(created["avatarColor"], "#8B5CF6");
    assert_eq!(created["rules"], "只发原创照片");
    assert_eq!(created["status"], "active");
    assert_eq!(created["joined"], true);
    assert_eq!(created["myRole"], "owner");
    assert_eq!(created["memberCount"], 1);
    assert_eq!(created["workCount"], 0);
    let created_id = created["id"].as_str().unwrap().to_owned();
    let (status, detail) = send(
        &app,
        "GET",
        &format!("/api/v1/communities/{created_id}"),
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["myRole"], "owner");

    // 名称唯一冲突（含大小写/与种子社区冲突）
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/communities",
        Some(&u1_token),
        Some(json!({ "name": "摄影小组" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "community_name_taken");
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/communities",
        Some(&u1_token),
        Some(json!({ "name": "Feel 社区" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "community_name_taken");

    // 创建数量上限（默认 3）：u2 已拥有 1 个，再建 2 个成功，第 4 个 409
    for name in ["摄影二组", "摄影三组"] {
        let (status, body) = send(
            &app,
            "POST",
            "/api/v1/communities",
            Some(&u2_token),
            Some(json!({ "name": name })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
    }
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/communities",
        Some(&u2_token),
        Some(json!({ "name": "摄影四组" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "community_limit_reached");

    // 我的社区包含新建社区
    let (_, mine) = send(&app, "GET", "/api/v1/me/communities", Some(&u2_token), None).await;
    let mine_ids = ids(&mine);
    assert!(mine_ids.contains(&created_id));
    assert!(mine_ids.contains(&"c1".to_owned()));
    assert_eq!(mine.as_array().unwrap().len(), 4);

    // 编辑社区：u3（c2 owner）
    let (_, u3_token) = common::login(&app, "13800000003").await;
    let (status, updated) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c2",
        Some(&u3_token),
        Some(json!({
            "name": "城市漫步2",
            "description": "新简介",
            "avatarColor": "#10B981",
            "rules": "新规则"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["name"], "城市漫步2");
    assert_eq!(updated["description"], "新简介");
    assert_eq!(updated["avatarColor"], "#10B981");
    assert_eq!(updated["rules"], "新规则");
    assert_eq!(updated["myRole"], "owner");

    // 改名冲突
    let (status, body) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c2",
        Some(&u3_token),
        Some(json!({ "name": "摄影小组" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "community_name_taken");

    // 权限：非管理员 403；游客 401；未知社区 404；平台 operator 可编辑任意社区
    let (status, body) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c2",
        Some(&u2_token),
        Some(json!({ "description": "越权" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "forbidden");
    let (status, _) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c2",
        None,
        Some(json!({ "description": "x" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c_nope",
        Some(&u1_token),
        Some(json!({ "description": "x" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, updated) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c2",
        Some(&u1_token),
        Some(json!({ "description": "运营修改" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(updated["description"], "运营修改");

    // 社区 moderator 不能编辑；升为 admin 后可编辑
    let (status, _) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c1",
        Some(&u2_token),
        Some(json!({ "description": "moderator 修改" })),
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
    let (status, updated) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c1",
        Some(&u2_token),
        Some(json!({ "description": "管理员修改" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(updated["description"], "管理员修改");
}

#[tokio::test]
#[serial]
async fn community_announcements_flow() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, u1_token) = common::login(&app, "13800000001").await; // c1 owner + 平台 operator
    let (_, u2_token) = common::login(&app, "13800000002").await; // c1 moderator（非管理员）
    let (_, u3_token) = common::login(&app, "13800000003").await; // c2 owner
    let (_, u4_token) = common::login(&app, "13800000004").await; // c1/c2 member

    // 初始空列表；未知社区 404
    let (status, list) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/announcements",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list.as_array().unwrap().len(), 0);
    let (status, _) = send(
        &app,
        "GET",
        "/api/v1/communities/nope/announcements",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // 权限：游客 401；社区 moderator / member 403
    let (status, _) = create_announcement(&app, &u1_token, "c1", json!({ "title": "公告" })).await;
    assert_eq!(status, StatusCode::CREATED);
    // 清掉刚才的测试公告以便后续断言简单：改为直接删掉
    let (_, list_one) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/announcements",
        None,
        None,
    )
    .await;
    let first_id = list_one[0]["id"].as_str().unwrap().to_owned();
    let (status, _) = send(
        &app,
        "DELETE",
        &format!("/api/v1/communities/c1/announcements/{first_id}"),
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/announcements",
        None,
        Some(json!({ "title": "x" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = create_announcement(&app, &u2_token, "c1", json!({ "title": "x" })).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = create_announcement(&app, &u4_token, "c1", json!({ "title": "x" })).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = create_announcement(&app, &u3_token, "c1", json!({ "title": "x" })).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // 参数校验
    let (status, body) =
        create_announcement(&app, &u1_token, "c1", json!({ "title": "   " })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request");
    let (status, _) =
        create_announcement(&app, &u1_token, "c1", json!({ "title": "长".repeat(101) })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = create_announcement(
        &app,
        &u1_token,
        "c1",
        json!({ "title": "标题", "body": "字".repeat(2001) }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // owner 创建公告
    let (status, first) = create_announcement(
        &app,
        &u1_token,
        "c1",
        json!({ "title": "社区公告", "body": "欢迎来到 Feel", "pinned": true }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{first}");
    assert_eq!(first["communityId"], "c1");
    assert_eq!(first["authorId"], "u1");
    assert_eq!(first["title"], "社区公告");
    assert_eq!(first["body"], "欢迎来到 Feel");
    assert_eq!(first["pinned"], true);
    assert!(common::is_iso_utc_millis(
        first["createdAt"].as_str().unwrap()
    ));
    let first_id = first["id"].as_str().unwrap().to_owned();

    let (status, second) =
        create_announcement(&app, &u1_token, "c1", json!({ "title": "第二条公告" })).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(second["body"], "");
    assert_eq!(second["pinned"], false);
    let second_id = second["id"].as_str().unwrap().to_owned();

    // 列表：创建时间倒序；分页；未知游标
    let (status, list) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/announcements",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(ids(&list), [second_id.clone(), first_id.clone()]);
    let (_, page1) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/announcements?limit=1",
        None,
        None,
    )
    .await;
    assert_eq!(ids(&page1), [second_id.as_str()]);
    let (_, page2) = send(
        &app,
        "GET",
        &format!("/api/v1/communities/c1/announcements?limit=1&cursor={second_id}"),
        None,
        None,
    )
    .await;
    assert_eq!(ids(&page2), [first_id.as_str()]);
    let (_, empty) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/announcements?cursor=ann_nope",
        None,
        None,
    )
    .await;
    assert_eq!(empty.as_array().unwrap().len(), 0);

    // 详情返回最新公告
    let (_, detail) = send(&app, "GET", "/api/v1/communities/c1", None, None).await;
    assert_eq!(detail["latestAnnouncement"]["id"], second_id);

    // 编辑公告
    let (status, updated) = send(
        &app,
        "PATCH",
        &format!("/api/v1/communities/c1/announcements/{first_id}"),
        Some(&u1_token),
        Some(json!({ "title": "改标题", "body": "改正文", "pinned": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["title"], "改标题");
    assert_eq!(updated["body"], "改正文");
    assert_eq!(updated["pinned"], false);
    let (status, _) = send(
        &app,
        "PATCH",
        &format!("/api/v1/communities/c1/announcements/{first_id}"),
        Some(&u1_token),
        Some(json!({ "title": "" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = send(
        &app,
        "PATCH",
        &format!("/api/v1/communities/c1/announcements/{first_id}"),
        Some(&u2_token),
        Some(json!({ "title": "越权" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // 跨社区公告不可见/不可改
    let (status, c2_ann) =
        create_announcement(&app, &u3_token, "c2", json!({ "title": "c2 公告" })).await;
    assert_eq!(status, StatusCode::CREATED);
    let c2_ann_id = c2_ann["id"].as_str().unwrap().to_owned();
    let (status, _) = send(
        &app,
        "PATCH",
        &format!("/api/v1/communities/c1/announcements/{c2_ann_id}"),
        Some(&u1_token),
        Some(json!({ "title": "错误路径" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = send(
        &app,
        "DELETE",
        &format!("/api/v1/communities/c1/announcements/{c2_ann_id}"),
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // 平台 operator 可管理任意社区公告；社区 owner 可删自己社区公告
    let (status, op_ann) =
        create_announcement(&app, &u1_token, "c2", json!({ "title": "运营公告" })).await;
    assert_eq!(status, StatusCode::CREATED);
    let op_ann_id = op_ann["id"].as_str().unwrap().to_owned();
    let (status, _) = send(
        &app,
        "DELETE",
        &format!("/api/v1/communities/c2/announcements/{op_ann_id}"),
        Some(&u3_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = send(
        &app,
        "DELETE",
        &format!("/api/v1/communities/c2/announcements/{op_ann_id}"),
        Some(&u3_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = create_announcement(&app, &u4_token, "c2", json!({ "title": "x" })).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
#[serial]
async fn pins_and_feed() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, u1_token) = common::login(&app, "13800000001").await; // c1 owner
    let (_, u2_token) = common::login(&app, "13800000002").await; // c1 moderator（不可管理）
    let (_, u3_token) = common::login(&app, "13800000003").await; // c2 owner

    let pin = |work: &str, kind: &str| json!({ "workId": work, "kind": kind });

    // 权限：游客 401，社区 moderator 403
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/pins",
        None,
        Some(pin("a1", "pin")),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/pins",
        Some(&u2_token),
        Some(pin("a1", "pin")),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "forbidden");

    // 置顶（幂等）
    let (status, first) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/pins",
        Some(&u1_token),
        Some(pin("a1", "pin")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert_eq!(first["communityId"], "c1");
    assert_eq!(first["workId"], "a1");
    assert_eq!(first["kind"], "pin");
    assert!(common::is_iso_utc_millis(
        first["pinnedAt"].as_str().unwrap()
    ));
    let (status, repeated) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/pins",
        Some(&u1_token),
        Some(pin("a1", "pin")),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(repeated["pinnedAt"], first["pinnedAt"]);

    // 再置顶 v2、a2；第 4 篇 → 409 pin_limit_reached
    for work in ["v2", "a2"] {
        let (status, body) = send(
            &app,
            "POST",
            "/api/v1/communities/c1/pins",
            Some(&u1_token),
            Some(pin(work, "pin")),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{work}: {body}");
    }
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/pins",
        Some(&u1_token),
        Some(pin("a3", "pin")),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["code"], "pin_limit_reached");

    // 精选不受置顶数量限制
    let (status, featured) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/pins",
        Some(&u1_token),
        Some(pin("a3", "feature")),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(featured["kind"], "feature");

    // 校验：非法参数 / 非本社区作品 / 草稿 / 不存在
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/pins",
        Some(&u1_token),
        Some(pin("a1", "boss")),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/pins",
        Some(&u1_token),
        Some(pin("b1", "pin")),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request");
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/pins",
        Some(&u1_token),
        Some(pin("a4", "pin")),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/pins",
        Some(&u1_token),
        Some(pin("w_nope", "pin")),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/nope/pins",
        Some(&u1_token),
        Some(pin("a1", "pin")),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // feed=pinned（3 篇）、分页、kind 过滤
    let (status, pinned_feed) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/works?feed=pinned",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let mut pinned_ids = ids(&pinned_feed);
    pinned_ids.sort();
    assert_eq!(pinned_ids, ["a1", "a2", "v2"]);
    let (_, pinned_videos) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/works?feed=pinned&kind=video",
        None,
        None,
    )
    .await;
    assert_eq!(ids(&pinned_videos), ["v2"]);
    let (_, pinned_page1) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/works?feed=pinned&limit=2",
        None,
        None,
    )
    .await;
    assert_eq!(pinned_page1.as_array().unwrap().len(), 2);
    let cursor = pinned_page1[1]["id"].as_str().unwrap().to_owned();
    let (_, pinned_page2) = send(
        &app,
        "GET",
        &format!("/api/v1/communities/c1/works?feed=pinned&limit=2&cursor={cursor}"),
        None,
        None,
    )
    .await;
    assert_eq!(pinned_page2.as_array().unwrap().len(), 1);
    let page1_ids = ids(&pinned_page1);
    assert!(!page1_ids.contains(&pinned_page2[0]["id"].as_str().unwrap().to_owned()));
    // 未置顶作品作为游标 → 空页
    let (_, empty) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/works?feed=pinned&cursor=a3",
        None,
        None,
    )
    .await;
    assert_eq!(empty.as_array().unwrap().len(), 0);

    // feed=featured 与 latest
    let (_, featured_feed) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/works?feed=featured",
        None,
        None,
    )
    .await;
    assert_eq!(ids(&featured_feed), ["a3"]);
    let (_, latest_feed) = send(&app, "GET", "/api/v1/communities/c1/works", None, None).await;
    assert_eq!(ids(&latest_feed), ["a1", "v2", "a2", "v1", "a3"]);
    let (status, body) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/works?feed=boss",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request");

    // 取消置顶/精选
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/pins/a1?kind=pin",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/pins/a1?kind=pin",
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/pins/a1",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/pins/a1?kind=boss",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/pins/a1?kind=pin",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/pins/a1?kind=pin",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // 取消后可再置顶 a3（恢复名额）；c2 owner 可管理自己社区置顶
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/pins",
        Some(&u1_token),
        Some(pin("a3", "pin")),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c2/pins",
        Some(&u3_token),
        Some(pin("b1", "pin")),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, c2_feed) = send(
        &app,
        "GET",
        "/api/v1/communities/c2/works?feed=pinned",
        None,
        None,
    )
    .await;
    assert_eq!(ids(&c2_feed), ["b1"]);
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/pins/a3?kind=feature",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, featured_feed) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/works?feed=featured",
        None,
        None,
    )
    .await;
    assert_eq!(featured_feed.as_array().unwrap().len(), 0);
}

#[tokio::test]
#[serial]
async fn reports_scoped_by_community() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, u1_token) = common::login(&app, "13800000001").await; // c1 owner + 平台 operator
    let (_, u2_token) = common::login(&app, "13800000002").await; // c1 moderator + 平台 moderator
    let (_, u3_token) = common::login(&app, "13800000003").await; // c2 owner
    let (_, u4_token) = common::login(&app, "13800000004").await; // c1/c2 member

    // 举报归属：作品 b1 → c2；作品 a1 → c1；评论 c1（在 a1 上）→ c1
    let (status, report_c2) = send(
        &app,
        "POST",
        "/api/v1/works/b1/reports",
        Some(&u1_token),
        Some(json!({ "reason": "c2 内容问题" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{report_c2}");
    assert_eq!(report_c2["communityId"], "c2");
    let c2_report_id = report_c2["id"].as_str().unwrap().to_owned();

    let (status, report_c1_work) = send(
        &app,
        "POST",
        "/api/v1/works/a1/reports",
        Some(&u2_token),
        Some(json!({ "reason": "c1 作品问题" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{report_c1_work}");
    assert_eq!(report_c1_work["communityId"], "c1");
    let c1_work_report_id = report_c1_work["id"].as_str().unwrap().to_owned();

    let (status, report_c1_comment) = send(
        &app,
        "POST",
        "/api/v1/comments/c1/reports",
        Some(&u3_token),
        Some(json!({ "reason": "c1 评论问题" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{report_c1_comment}");
    assert_eq!(report_c1_comment["communityId"], "c1");
    assert_eq!(report_c1_comment["targetType"], "comment");
    let c1_comment_report_id = report_c1_comment["id"].as_str().unwrap().to_owned();

    // 普通成员（无平台审核权限，也无社区管理角色）→ 403
    let (status, body) = send(
        &app,
        "GET",
        "/api/v1/moderation/reports",
        Some(&u4_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "forbidden");

    // 社区 owner（u3 是 c2 owner，c1 只是 member）：只能看 c2 的举报
    let (status, list) = send(
        &app,
        "GET",
        "/api/v1/moderation/reports",
        Some(&u3_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(ids(&list), [c2_report_id.as_str()]);
    assert_eq!(list[0]["communityId"], "c2");
    let (_, filtered) = send(
        &app,
        "GET",
        "/api/v1/moderation/reports?communityId=c2",
        Some(&u3_token),
        None,
    )
    .await;
    assert_eq!(ids(&filtered), [c2_report_id.as_str()]);
    let (status, _) = send(
        &app,
        "GET",
        "/api/v1/moderation/reports?communityId=c1",
        Some(&u3_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send(
        &app,
        "GET",
        "/api/v1/moderation/reports?communityId=nope",
        Some(&u3_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // u3 不能处理 c1 的举报；可处理 c2 的
    let (status, _) = send(
        &app,
        "POST",
        &format!("/api/v1/moderation/reports/{c1_work_report_id}/resolve"),
        Some(&u3_token),
        Some(json!({ "decision": "dismiss" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, resolved) = send(
        &app,
        "POST",
        &format!("/api/v1/moderation/reports/{c2_report_id}/resolve"),
        Some(&u3_token),
        Some(json!({ "decision": "dismiss" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{resolved}");
    assert_eq!(resolved["status"], "dismissed");
    assert_eq!(resolved["communityId"], "c2");
    let (_, dismissed) = send(
        &app,
        "GET",
        "/api/v1/moderation/reports?status=dismissed",
        Some(&u3_token),
        None,
    )
    .await;
    assert_eq!(ids(&dismissed), [c2_report_id.as_str()]);

    // 平台 moderator（u2）：可见全部，可筛选
    let (status, all_pending) = send(
        &app,
        "GET",
        "/api/v1/moderation/reports",
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let mut pending_ids = ids(&all_pending);
    pending_ids.sort();
    let mut expected = vec![c1_work_report_id.clone(), c1_comment_report_id.clone()];
    expected.sort();
    assert_eq!(pending_ids, expected);
    let (_, pending_c1) = send(
        &app,
        "GET",
        "/api/v1/moderation/reports?communityId=c1",
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(pending_c1.as_array().unwrap().len(), 2);
    let (_, pending_c2) = send(
        &app,
        "GET",
        "/api/v1/moderation/reports?communityId=c2",
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(pending_c2.as_array().unwrap().len(), 0);
    let (_, dismissed_c2) = send(
        &app,
        "GET",
        "/api/v1/moderation/reports?communityId=c2&status=dismissed",
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(ids(&dismissed_c2), [c2_report_id.as_str()]);
    let (status, _) = send(
        &app,
        "GET",
        "/api/v1/moderation/reports?communityId=nope",
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send(
        &app,
        "GET",
        "/api/v1/moderation/reports?communityId=bad%00",
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // 平台 moderator 可处理任意社区举报
    let (status, resolved) = send(
        &app,
        "POST",
        &format!("/api/v1/moderation/reports/{c1_work_report_id}/resolve"),
        Some(&u2_token),
        Some(json!({ "decision": "dismiss" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(resolved["status"], "dismissed");

    // 社区 moderator 角色（u4 被 u1 设为 c1 moderator）即可审核 c1，但仍不能审核 c2
    let (status, _) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c1/members/u4/role",
        Some(&u1_token),
        Some(json!({ "role": "moderator" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, list) = send(
        &app,
        "GET",
        "/api/v1/moderation/reports",
        Some(&u4_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(ids(&list), [c1_comment_report_id.as_str()]);
    let (status, _) = send(
        &app,
        "POST",
        &format!("/api/v1/moderation/reports/{c2_report_id}/resolve"),
        Some(&u4_token),
        Some(json!({ "decision": "dismiss" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, resolved) = send(
        &app,
        "POST",
        &format!("/api/v1/moderation/reports/{c1_comment_report_id}/resolve"),
        Some(&u4_token),
        Some(json!({ "decision": "dismiss" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(resolved["status"], "dismissed");
}

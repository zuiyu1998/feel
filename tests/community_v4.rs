//! 社区迭代 4 集成测试（契约 v5.3）：社区归档、封禁/禁言列表、举报目标摘要、社区内搜索。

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
                .or_else(|| item["userId"].as_str())
                .unwrap_or_else(|| panic!("no id in {item}"))
                .to_owned()
        })
        .collect()
}

#[tokio::test]
#[serial]
async fn archive_flow() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, u1_token) = common::login(&app, "13800000001").await; // c1 owner + 平台 operator
    let (_, u2_token) = common::login(&app, "13800000002").await; // c1 moderator + 平台 moderator
    let (_, u3_token) = common::login(&app, "13800000003").await; // c2 owner
    let (_, u4_token) = common::login(&app, "13800000004").await; // c1/c2 member

    // 归档前在 c2 创建草稿，稍后验证归档禁止发布
    let (status, draft) = send(
        &app,
        "POST",
        "/api/v1/works",
        Some(&u3_token),
        Some(json!({
            "title": "归档前草稿",
            "body": "正文",
            "kind": "article",
            "coverColor": "#FDE68A",
            "communityId": "c2"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    let draft_id = draft["id"].as_str().unwrap().to_owned();

    // 权限：游客 401；社区 moderator / 普通成员 403；未知社区 404
    let (status, _) = send(&app, "POST", "/api/v1/communities/c2/archive", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/archive",
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "forbidden");
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c2/archive",
        Some(&u4_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/nope/archive",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // c2 owner 归档 c2
    let (status, archived) = send(
        &app,
        "POST",
        "/api/v1/communities/c2/archive",
        Some(&u3_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{archived}");
    assert_eq!(archived["id"], "c2");
    assert_eq!(archived["status"], "archived");
    assert_eq!(archived["myRole"], "owner");

    // 归档后只读：列表不展示，但详情/成员/作品/统计仍可读
    let (_, list) = send(&app, "GET", "/api/v1/communities", None, None).await;
    assert_eq!(ids(&list), ["c1"]);
    let (status, detail) = send(&app, "GET", "/api/v1/communities/c2", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["status"], "archived");
    let (status, works) = send(&app, "GET", "/api/v1/communities/c2/works", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(ids(&works), ["b1", "b2"]);
    let (status, stats) = send(&app, "GET", "/api/v1/communities/c2/stats", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(stats["memberCount"], 2);
    let (_, mine) = send(&app, "GET", "/api/v1/me/communities", Some(&u3_token), None).await;
    let c2_mine = mine
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["community"]["id"] == "c2")
        .unwrap();
    assert_eq!(c2_mine["community"]["status"], "archived");

    // 归档后禁止：发布草稿、发帖、评论、加入 → 403 community_archived
    let (status, body) = send(
        &app,
        "POST",
        &format!("/api/v1/works/{draft_id}/publish"),
        Some(&u3_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "community_archived");
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/works",
        Some(&u4_token),
        Some(json!({
            "title": "归档社区发帖",
            "body": "正文",
            "kind": "article",
            "coverColor": "#FDE68A",
            "communityId": "c2"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "community_archived");
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/works/b1/comments",
        Some(&u4_token),
        Some(json!({ "body": "归档社区评论" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "community_archived");
    let (new_id, new_token) = common::register(&app, "13800007793", "归档测试").await;
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/communities/c2/join",
        Some(&new_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "community_archived");
    let _ = new_id;

    // 未归档社区不受影响
    let (status, work) = send(
        &app,
        "POST",
        "/api/v1/works",
        Some(&u4_token),
        Some(json!({
            "title": "c1 正常发帖",
            "body": "正文",
            "kind": "article",
            "coverColor": "#FDE68A"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{work}");
    assert_eq!(work["communityId"], "c1");
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/works/a1/comments",
        Some(&u4_token),
        Some(json!({ "body": "c1 正常评论" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // 取消归档：游客 401；无管理权限 403；平台 operator 可操作 → 200 status active
    let (status, _) = send(&app, "POST", "/api/v1/communities/c2/unarchive", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c2/unarchive",
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, active) = send(
        &app,
        "POST",
        "/api/v1/communities/c2/unarchive",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{active}");
    assert_eq!(active["status"], "active");

    // 恢复后可发布草稿、加入、发帖
    let (status, published) = send(
        &app,
        "POST",
        &format!("/api/v1/works/{draft_id}/publish"),
        Some(&u3_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{published}");
    assert_eq!(published["status"], "published");
    let (status, membership) = send(
        &app,
        "POST",
        "/api/v1/communities/c2/join",
        Some(&new_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{membership}");
    let (status, work) = send(
        &app,
        "POST",
        "/api/v1/works",
        Some(&u4_token),
        Some(json!({
            "title": "恢复后发帖",
            "body": "正文",
            "kind": "article",
            "coverColor": "#FDE68A",
            "communityId": "c2"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{work}");

    // admin 也可归档/取消归档（c1 升 u2 为 admin）
    let (status, _) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c1/members/u2/role",
        Some(&u1_token),
        Some(json!({ "role": "admin" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, archived) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/archive",
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(archived["status"], "archived");
    let (_, list) = send(&app, "GET", "/api/v1/communities", None, None).await;
    assert!(!ids(&list).contains(&"c1".to_owned()));
    let (status, active) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/unarchive",
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(active["status"], "active");
}

#[tokio::test]
#[serial]
async fn bans_list_flow() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, u1_token) = common::login(&app, "13800000001").await;
    let (_, u2_token) = common::login(&app, "13800000002").await;
    let (_, u3_token) = common::login(&app, "13800000003").await;
    let (_, u4_token) = common::login(&app, "13800000004").await;

    // 初始空列表；权限：游客 401，普通成员 403；未知社区 404
    let (status, empty) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/bans",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(empty.as_array().unwrap().len(), 0);
    let (status, _) = send(&app, "GET", "/api/v1/communities/c1/bans", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/bans",
        Some(&u4_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send(
        &app,
        "GET",
        "/api/v1/communities/nope/bans",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // 产生两条处分：禁言 u3，禁言后封禁 u4
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/members/u4/mute",
        Some(&u2_token),
        Some(json!({ "durationSeconds": 3600, "reason": "刷屏" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/members/u3/mute",
        Some(&u2_token),
        Some(json!({ "durationSeconds": 60, "reason": "灌水" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, banned) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/bans",
        Some(&u1_token),
        Some(json!({ "userId": "u4", "reason": "广告" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{banned}");

    // moderator 可查看列表：u4 封禁（reason 广告、mutedUntil null），u3 禁言
    let (status, list) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/bans",
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list.as_array().unwrap().len(), 2);
    let by_user = |user_id: &str| -> Value {
        list.as_array()
            .unwrap()
            .iter()
            .find(|item| item["userId"] == user_id)
            .cloned()
            .unwrap_or_else(|| panic!("missing {user_id} in {list}"))
    };
    let u4_sanction = by_user("u4");
    assert_eq!(u4_sanction["communityId"], "c1");
    assert_eq!(u4_sanction["banned"], true);
    assert!(u4_sanction["mutedUntil"].is_null());
    assert_eq!(u4_sanction["reason"], "广告");
    let u3_sanction = by_user("u3");
    assert_eq!(u3_sanction["banned"], false);
    assert!(u3_sanction["mutedUntil"].is_string());
    assert_eq!(u3_sanction["reason"], "灌水");

    // 分页：limit=1 + cursor=userId
    let (_, page1) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/bans?limit=1",
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(page1.as_array().unwrap().len(), 1);
    let first_user = page1[0]["userId"].as_str().unwrap().to_owned();
    let (_, page2) = send(
        &app,
        "GET",
        &format!("/api/v1/communities/c1/bans?limit=1&cursor={first_user}"),
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(page2.as_array().unwrap().len(), 1);
    assert_ne!(page2[0]["userId"], first_user);
    let (_, empty) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/bans?cursor=u999",
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(empty.as_array().unwrap().len(), 0);
    let (status, _) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/bans?limit=51",
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // 无权限：普通成员 u3、被封禁 u4、非本社区的平台 moderator 均 403；平台 operator 任意社区可看
    let (status, _) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/bans",
        Some(&u3_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/bans",
        Some(&u4_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, c2_bans) = send(
        &app,
        "GET",
        "/api/v1/communities/c2/bans",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(c2_bans.as_array().unwrap().len(), 0);
    let (status, _) = send(
        &app,
        "GET",
        "/api/v1/communities/c2/bans",
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // c2 的处分：u4 加入 c2 后被 u3（c2 owner）禁言，owner/operator 可看
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c2/members/u4/mute",
        Some(&u3_token),
        Some(json!({ "durationSeconds": 60 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, c2_list) = send(
        &app,
        "GET",
        "/api/v1/communities/c2/bans",
        Some(&u3_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(ids(&c2_list), ["u4"]);

    // 解封/解禁后列表移除对应行
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/bans/u4",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, list) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/bans",
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["userId"], "u3");
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/members/u3/mute",
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, list) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/bans",
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(list.as_array().unwrap().len(), 0);
    // u4 解封后可重新加入 c1
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/join",
        Some(&u4_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
#[serial]
async fn reports_target_summary() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, u1_token) = common::login(&app, "13800000001").await; // 平台 operator
    let (_, u3_token) = common::login(&app, "13800000003").await; // c2 owner
    let (_, u4_token) = common::login(&app, "13800000004").await;

    // 举报 c2 作品 b1
    let (status, work_report) = send(
        &app,
        "POST",
        "/api/v1/works/b1/reports",
        Some(&u4_token),
        Some(json!({ "reason": "作品问题" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{work_report}");
    let work_target = &work_report["target"];
    assert_eq!(work_target["type"], "work");
    assert_eq!(work_target["workId"], "b1");
    assert_eq!(work_target["workTitle"], "城市漫步的第一条路线");
    assert_eq!(work_target["authorId"], "u3");
    assert!(work_target["body"].is_null());
    assert!(work_target["excerpt"].is_string());
    assert!(work_target["excerpt"].as_str().unwrap().contains("旧码头"));

    // 举报 c1 评论 c1（在 a1 上，作者 u2）
    let (status, comment_report) = send(
        &app,
        "POST",
        "/api/v1/comments/c1/reports",
        Some(&u3_token),
        Some(json!({ "reason": "评论问题" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{comment_report}");
    let comment_target = &comment_report["target"];
    assert_eq!(comment_target["type"], "comment");
    assert_eq!(comment_target["workId"], "a1");
    assert_eq!(comment_target["workTitle"], "把日子过成一张明信片");
    assert_eq!(comment_target["authorId"], "u2");
    assert_eq!(comment_target["body"], "这篇看得我也想去河边走走。");
    assert!(comment_target["excerpt"].is_null());

    // 列表（平台 operator）带目标摘要
    let (status, c2_reports) = send(
        &app,
        "GET",
        "/api/v1/moderation/reports?communityId=c2",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{c2_reports}");
    assert_eq!(c2_reports.as_array().unwrap().len(), 1);
    assert_eq!(c2_reports[0]["target"]["type"], "work");
    assert_eq!(c2_reports[0]["target"]["workTitle"], "城市漫步的第一条路线");
    assert_eq!(c2_reports[0]["target"]["authorId"], "u3");
    assert_eq!(c2_reports[0]["target"]["excerpt"], work_target["excerpt"]);

    let (_, c1_reports) = send(
        &app,
        "GET",
        "/api/v1/moderation/reports?communityId=c1",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(c1_reports.as_array().unwrap().len(), 1);
    assert_eq!(c1_reports[0]["target"]["type"], "comment");
    assert_eq!(c1_reports[0]["target"]["workId"], "a1");
    assert_eq!(c1_reports[0]["target"]["authorId"], "u2");
    assert_eq!(
        c1_reports[0]["target"]["body"],
        "这篇看得我也想去河边走走。"
    );
    assert!(c1_reports[0]["target"]["excerpt"].is_null());

    // 社区 owner（c2）看自己社区举报也带摘要
    let (status, scoped) = send(
        &app,
        "GET",
        "/api/v1/moderation/reports",
        Some(&u3_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(scoped.as_array().unwrap().len(), 1);
    assert_eq!(scoped[0]["communityId"], "c2");
    assert_eq!(scoped[0]["target"]["workId"], "b1");

    // 处理举报响应同样带目标摘要
    let comment_report_id = comment_report["id"].as_str().unwrap();
    let (status, resolved) = send(
        &app,
        "POST",
        &format!("/api/v1/moderation/reports/{comment_report_id}/resolve"),
        Some(&u1_token),
        Some(json!({ "decision": "dismiss" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{resolved}");
    assert_eq!(resolved["target"]["type"], "comment");
    assert_eq!(resolved["target"]["workTitle"], "把日子过成一张明信片");
    assert_eq!(resolved["target"]["body"], "这篇看得我也想去河边走走。");

    let work_report_id = work_report["id"].as_str().unwrap();
    let (status, resolved) = send(
        &app,
        "POST",
        &format!("/api/v1/moderation/reports/{work_report_id}/resolve"),
        Some(&u3_token),
        Some(json!({ "decision": "dismiss" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{resolved}");
    assert_eq!(resolved["target"]["type"], "work");
    assert_eq!(resolved["target"]["workId"], "b1");
    assert_eq!(resolved["target"]["excerpt"], work_target["excerpt"]);
}

#[tokio::test]
#[serial]
async fn community_search_flow() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    // c1 关键字搜索：标题或正文、仅已发布
    let (_, by_body) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/works?q=%E7%9B%B8%E6%9C%BA",
        None,
        None,
    )
    .await;
    assert_eq!(ids(&by_body), ["a1"]);
    let (_, by_title) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/works?q=%E6%89%8B%E9%A3%8E%E7%90%B4",
        None,
        None,
    )
    .await;
    assert_eq!(ids(&by_title), ["v2"]);
    let (_, multiple) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/works?q=%E5%B8%82%E5%9C%BA",
        None,
        None,
    )
    .await;
    assert_eq!(ids(&multiple), ["a2"]);
    // 草稿（a4 含「草稿」）不出现
    let (_, none) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/works?q=%E8%8D%89%E7%A8%BF",
        None,
        None,
    )
    .await;
    assert_eq!(none.as_array().unwrap().len(), 0);

    // c2 搜索：标题/正文
    let (_, c2_wharf) = send(
        &app,
        "GET",
        "/api/v1/communities/c2/works?q=%E7%A0%81%E5%A4%B4",
        None,
        None,
    )
    .await;
    assert_eq!(ids(&c2_wharf), ["b1"]);
    let (_, c2_city) = send(
        &app,
        "GET",
        "/api/v1/communities/c2/works?q=%E5%9F%8E%E5%B8%82",
        None,
        None,
    )
    .await;
    assert_eq!(ids(&c2_city), ["b1", "b2"]);

    // 大小写不敏感（新建含英文标题的作品并发布）
    let (_, u1_token) = common::login(&app, "13800000001").await;
    let (status, work) = send(
        &app,
        "POST",
        "/api/v1/works",
        Some(&u1_token),
        Some(json!({
            "title": "Hello World 测试",
            "body": "Some Body Text",
            "kind": "article",
            "coverColor": "#FDE68A"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{work}");
    let new_id = work["id"].as_str().unwrap().to_owned();
    let (status, _) = send(
        &app,
        "POST",
        &format!("/api/v1/works/{new_id}/publish"),
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, case_insensitive) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/works?q=hello",
        None,
        None,
    )
    .await;
    assert_eq!(ids(&case_insensitive), [new_id.as_str()]);
    let (_, body_insensitive) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/works?q=BODY",
        None,
        None,
    )
    .await;
    assert_eq!(ids(&body_insensitive), [new_id.as_str()]);

    // 与 kind / 分页 / feed 组合
    let (_, kind_filtered) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/works?q=%E5%B8%82%E5%9C%BA&kind=video",
        None,
        None,
    )
    .await;
    assert_eq!(kind_filtered.as_array().unwrap().len(), 0);
    let (_, page1) = send(
        &app,
        "GET",
        "/api/v1/communities/c2/works?q=%E5%9F%8E%E5%B8%82&limit=1",
        None,
        None,
    )
    .await;
    assert_eq!(ids(&page1), ["b1"]);
    let (_, page2) = send(
        &app,
        "GET",
        "/api/v1/communities/c2/works?q=%E5%9F%8E%E5%B8%82&limit=1&cursor=b1",
        None,
        None,
    )
    .await;
    assert_eq!(ids(&page2), ["b2"]);

    // 与 feed=pinned 组合（u3 置顶 b1）
    let (_, u3_token) = common::login(&app, "13800000003").await;
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c2/pins",
        Some(&u3_token),
        Some(json!({ "workId": "b1", "kind": "pin" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, pinned_match) = send(
        &app,
        "GET",
        "/api/v1/communities/c2/works?feed=pinned&q=%E7%A0%81%E5%A4%B4",
        None,
        None,
    )
    .await;
    assert_eq!(ids(&pinned_match), ["b1"]);
    let (_, pinned_none) = send(
        &app,
        "GET",
        "/api/v1/communities/c2/works?feed=pinned&q=%E8%A7%92%E8%90%BD",
        None,
        None,
    )
    .await;
    assert_eq!(pinned_none.as_array().unwrap().len(), 0);

    // 参数校验：q 过长 400；空/控制字符按未传搜索词处理
    let long_q = format!("/api/v1/communities/c1/works?q={}", "a".repeat(51));
    let (status, _) = send(&app, "GET", &long_q, None, None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, all) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/works?q=%00",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(all.as_array().unwrap().len(), 6);
    let (status, _) = send(
        &app,
        "GET",
        "/api/v1/communities/nope/works?q=hello",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

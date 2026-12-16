//! 社区迭代 5 集成测试（契约 v5.4）：成员/作品排行、社区推荐发现页。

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
                .or_else(|| item["work"]["id"].as_str())
                .unwrap_or_else(|| panic!("no id in {item}"))
                .to_owned()
        })
        .collect()
}

#[tokio::test]
#[serial]
async fn member_and_work_leaderboards() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    // 成员贡献排行 c1：u1(25) > u3(14) > u2(13) > u4(12)
    let (status, members) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/leaderboard/members",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{members}");
    assert_eq!(members.as_array().unwrap().len(), 4);
    let member_ids: Vec<&str> = members
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["member"]["user"]["id"].as_str().unwrap())
        .collect();
    assert_eq!(member_ids, ["u1", "u3", "u2", "u4"]);
    let ranks: Vec<i64> = members
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["rank"].as_i64().unwrap())
        .collect();
    assert_eq!(ranks, [1, 2, 3, 4]);
    let top = &members[0];
    assert_eq!(top["member"]["role"], "owner");
    assert_eq!(top["score"], 25);
    assert_eq!(top["workCount"], 2);
    assert_eq!(top["likesReceived"], 4);
    assert_eq!(top["commentCount"], 1);
    assert!(top["member"]["badgeCount"].is_number());
    assert!(common::is_iso_utc_millis(
        top["member"]["joinedAt"].as_str().unwrap()
    ));
    assert!(common::is_iso_utc_millis(
        top["member"]["lastActiveAt"].as_str().unwrap()
    ));
    let u3 = &members[1];
    assert_eq!(u3["member"]["role"], "member");
    assert_eq!(u3["score"], 14);
    assert_eq!(u3["workCount"], 1);
    assert_eq!(u3["likesReceived"], 3);
    assert_eq!(u3["commentCount"], 1);
    let u2 = &members[2];
    assert_eq!(u2["member"]["role"], "moderator");
    assert_eq!(u2["score"], 13);
    assert_eq!(u2["likesReceived"], 1);
    assert_eq!(u2["commentCount"], 2);
    let u4 = &members[3];
    assert_eq!(u4["score"], 12);
    assert_eq!(u4["workCount"], 1);
    assert_eq!(u4["likesReceived"], 2);
    assert_eq!(u4["commentCount"], 0);

    // limit 与错误参数
    let (_, limited) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/leaderboard/members?limit=2",
        None,
        None,
    )
    .await;
    assert_eq!(limited.as_array().unwrap().len(), 2);
    assert_eq!(limited[0]["rank"], 1);
    assert_eq!(limited[1]["rank"], 2);
    for bad in [0, 51] {
        let (status, _) = send(
            &app,
            "GET",
            &format!("/api/v1/communities/c1/leaderboard/members?limit={bad}"),
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let (status, _) = send(
        &app,
        "GET",
        "/api/v1/communities/nope/leaderboard/members",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // c2 成员排行：u3 / u4 同分 10，按用户 id 升序
    let (_, c2_members) = send(
        &app,
        "GET",
        "/api/v1/communities/c2/leaderboard/members",
        None,
        None,
    )
    .await;
    let c2_ids: Vec<&str> = c2_members
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["member"]["user"]["id"].as_str().unwrap())
        .collect();
    assert_eq!(c2_ids, ["u3", "u4"]);
    assert_eq!(c2_members[0]["score"], 10);
    assert_eq!(c2_members[1]["score"], 10);
    assert_eq!(c2_members[0]["rank"], 1);
    assert_eq!(c2_members[1]["rank"], 2);

    // 作品热度排行 c1：v2(159) > a1(108) > a2(67) > v1(56) > a3(22)
    let (status, works) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/leaderboard/works",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{works}");
    assert_eq!(works.as_array().unwrap().len(), 5);
    let work_ids: Vec<&str> = works
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["work"]["id"].as_str().unwrap())
        .collect();
    assert_eq!(work_ids, ["v2", "a1", "a2", "v1", "a3"]);
    assert_eq!(works[0]["rank"], 1);
    assert_eq!(works[0]["score"], 159);
    assert_eq!(works[0]["commentCount"], 0);
    assert_eq!(works[0]["work"]["kind"], "video");
    assert_eq!(works[0]["work"]["stats"]["uniqueViews"], 150);
    assert_eq!(works[1]["score"], 108);
    assert_eq!(works[1]["commentCount"], 4);
    assert_eq!(works[2]["score"], 67);
    assert_eq!(works[3]["score"], 56);
    assert_eq!(works[4]["score"], 22);
    assert_eq!(works[4]["work"]["id"], "a3");
    // 草稿 a4 不出现
    assert!(!work_ids.contains(&"a4"));

    // 作品排行 c2 与 limit/404
    let (_, c2_works) = send(
        &app,
        "GET",
        "/api/v1/communities/c2/leaderboard/works",
        None,
        None,
    )
    .await;
    assert_eq!(ids(&c2_works), ["b1", "b2"]);
    assert_eq!(c2_works[0]["score"], 15);
    assert_eq!(c2_works[1]["score"], 5);
    let (_, c1_top) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/leaderboard/works?limit=1",
        None,
        None,
    )
    .await;
    assert_eq!(ids(&c1_top), ["v2"]);
    assert_eq!(c1_top[0]["rank"], 1);
    let (status, _) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/leaderboard/works?limit=0",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = send(
        &app,
        "GET",
        "/api/v1/communities/nope/leaderboard/works",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // 动态更新：u4 在 c1 发布新作品，获得 u1 的阅读/收藏/点赞/评论
    let (_, u1_token) = common::login(&app, "13800000001").await;
    let (_, u4_token) = common::login(&app, "13800000004").await;
    let (status, work) = send(
        &app,
        "POST",
        "/api/v1/works",
        Some(&u4_token),
        Some(json!({
            "title": "排行榜新作品",
            "body": "排行榜测试正文",
            "kind": "article",
            "coverColor": "#FDE68A"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{work}");
    let work_id = work["id"].as_str().unwrap().to_owned();
    let (status, _) = send(
        &app,
        "POST",
        &format!("/api/v1/works/{work_id}/publish"),
        Some(&u4_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send(
        &app,
        "POST",
        &format!("/api/v1/works/{work_id}/views"),
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send(
        &app,
        "PUT",
        &format!("/api/v1/works/{work_id}/save"),
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send(
        &app,
        "PUT",
        &format!("/api/v1/works/{work_id}/like"),
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send(
        &app,
        "POST",
        &format!("/api/v1/works/{work_id}/comments"),
        Some(&u1_token),
        Some(json!({ "body": "不错" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // 新作品热度 = 1 + 5 + 2 + 3 = 11，进入排行第 6
    let (_, works) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/leaderboard/works",
        None,
        None,
    )
    .await;
    assert_eq!(works.as_array().unwrap().len(), 6);
    let new_work = works
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["work"]["id"] == work_id.as_str())
        .unwrap();
    assert_eq!(new_work["score"], 11);
    assert_eq!(new_work["commentCount"], 1);
    assert_eq!(new_work["rank"], 6);

    // 成员排行随贡献变化：u1 评论数 +1 → 26；u4 作品 +1、获赞 +1 → 23（超过 u3 升到第 2）
    let (_, members) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/leaderboard/members",
        None,
        None,
    )
    .await;
    let order: Vec<&str> = members
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["member"]["user"]["id"].as_str().unwrap())
        .collect();
    assert_eq!(order, ["u1", "u4", "u3", "u2"]);
    assert_eq!(members[0]["score"], 26);
    assert_eq!(members[0]["commentCount"], 2);
    assert_eq!(members[1]["score"], 23);
    assert_eq!(members[1]["workCount"], 2);
    assert_eq!(members[1]["likesReceived"], 3);
    assert_eq!(members[1]["rank"], 2);
}

#[tokio::test]
#[serial]
async fn discover_communities_flow() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    // 游客：c1(63) > c2(28)
    let (status, list) = send(&app, "GET", "/api/v1/discover/communities", None, None).await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list.as_array().unwrap().len(), 2);
    let first = &list[0];
    assert_eq!(first["community"]["id"], "c1");
    assert_eq!(first["score"], 63);
    assert_eq!(first["recentMembers7d"], 4);
    assert_eq!(first["recentWorks7d"], 5);
    assert_eq!(first["community"]["memberCount"], 4);
    assert_eq!(first["community"]["workCount"], 5);
    assert_eq!(first["community"]["joined"], false);
    assert!(first["community"]["myRole"].is_null());
    let second = &list[1];
    assert_eq!(second["community"]["id"], "c2");
    assert_eq!(second["score"], 28);
    assert_eq!(second["recentMembers7d"], 2);
    assert_eq!(second["recentWorks7d"], 2);

    // limit 与非法参数
    let (_, top) = send(
        &app,
        "GET",
        "/api/v1/discover/communities?limit=1",
        None,
        None,
    )
    .await;
    assert_eq!(top.as_array().unwrap().len(), 1);
    assert_eq!(top[0]["community"]["id"], "c1");
    for bad in [0, 51] {
        let (status, _) = send(
            &app,
            "GET",
            &format!("/api/v1/discover/communities?limit={bad}"),
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    // 登录用户：joined / myRole 随查看者变化
    let (_, u1_token) = common::login(&app, "13800000001").await;
    let (_, u3_token) = common::login(&app, "13800000003").await;
    let (_, u2_token) = common::login(&app, "13800000002").await;
    let (_, as_u1) = send(
        &app,
        "GET",
        "/api/v1/discover/communities",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(as_u1[0]["community"]["joined"], true);
    assert_eq!(as_u1[0]["community"]["myRole"], "owner");
    assert_eq!(as_u1[1]["community"]["joined"], false);
    assert!(as_u1[1]["community"]["myRole"].is_null());
    let (_, as_u3) = send(
        &app,
        "GET",
        "/api/v1/discover/communities",
        Some(&u3_token),
        None,
    )
    .await;
    assert_eq!(as_u3[0]["community"]["myRole"], "member");
    assert_eq!(as_u3[1]["community"]["myRole"], "owner");
    assert_eq!(as_u3[1]["community"]["joined"], true);

    // 新建社区进入发现页：1 成员、0 作品 → 2 + 0 + 5 + 0 = 7
    let (status, created) = send(
        &app,
        "POST",
        "/api/v1/communities",
        Some(&u2_token),
        Some(json!({ "name": "摄影小组", "description": "一起拍照" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let new_id = created["id"].as_str().unwrap().to_owned();
    let (_, list) = send(&app, "GET", "/api/v1/discover/communities", None, None).await;
    assert_eq!(list.as_array().unwrap().len(), 3);
    assert_eq!(list[2]["community"]["id"], new_id);
    assert_eq!(list[2]["score"], 7);
    assert_eq!(list[2]["recentMembers7d"], 1);
    assert_eq!(list[2]["recentWorks7d"], 0);

    // 归档社区不出现在发现页
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c2/archive",
        Some(&u3_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, list) = send(&app, "GET", "/api/v1/discover/communities", None, None).await;
    let discover_ids: Vec<&str> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["community"]["id"].as_str().unwrap())
        .collect();
    assert_eq!(discover_ids, ["c1", new_id.as_str()]);
    // 取消归档后恢复
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c2/unarchive",
        Some(&u3_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, list) = send(&app, "GET", "/api/v1/discover/communities", None, None).await;
    assert_eq!(list.as_array().unwrap().len(), 3);
    assert_eq!(list[1]["community"]["id"], "c2");

    // 新社区发布作品后热度上升：7 + 3(作品) + 4(7日新作品) = 14，超过 c2(28)? 仍低于 c2
    let (status, work) = send(
        &app,
        "POST",
        "/api/v1/works",
        Some(&u2_token),
        Some(json!({
            "title": "新社区第一篇",
            "body": "正文",
            "kind": "article",
            "coverColor": "#FDE68A",
            "communityId": new_id
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{work}");
    let work_id = work["id"].as_str().unwrap();
    let (status, _) = send(
        &app,
        "POST",
        &format!("/api/v1/works/{work_id}/publish"),
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, list) = send(&app, "GET", "/api/v1/discover/communities", None, None).await;
    let new_community = list
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["community"]["id"] == new_id.as_str())
        .unwrap();
    assert_eq!(new_community["score"], 14);
    assert_eq!(new_community["recentWorks7d"], 1);
    assert_eq!(new_community["community"]["workCount"], 1);
}

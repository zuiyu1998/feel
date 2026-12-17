//! 社区自定义等级徽章集成测试（契约 v5.6）：D&D 风格 1–20 级名称配置、成员授予/撤销与展示。

mod common;

use axum::http::StatusCode;
use common::{send, setup};
use serde_json::{Value, json};
use serial_test::serial;

fn member_of<'a>(members: &'a Value, user_id: &str) -> &'a Value {
    members
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["user"]["id"] == user_id)
        .unwrap_or_else(|| panic!("missing member {user_id}"))
}

#[tokio::test]
#[serial]
async fn badge_levels_defaults_custom_and_reset() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, u1_token) = common::login(&app, "13800000001").await; // c1 owner + 平台 operator
    let (_, u2_token) = common::login(&app, "13800000002").await; // c1 moderator
    let (_, u3_token) = common::login(&app, "13800000003").await; // c2 owner，c1 普通成员
    let (_, u4_token) = common::login(&app, "13800000004").await; // c1/c2 普通成员

    // 默认 20 级：名称 = 社区名称 + lv + 等级
    let (status, levels) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/badge-levels",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{levels}");
    let list = levels.as_array().unwrap();
    assert_eq!(list.len(), 20);
    for (index, item) in list.iter().enumerate() {
        let level = index as i64 + 1;
        assert_eq!(item["level"], level);
        assert_eq!(item["name"], format!("Feel 社区lv{level}"));
        assert_eq!(item["custom"], false);
    }
    assert_eq!(list[0]["name"], "Feel 社区lv1");
    assert_eq!(list[19]["name"], "Feel 社区lv20");
    let (status, _) = send(
        &app,
        "GET",
        "/api/v1/communities/nope/badge-levels",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // 权限：游客 401；社区 moderator / 普通成员 / 其他社区 owner 403
    let (status, _) = send(
        &app,
        "PUT",
        "/api/v1/communities/c1/badge-levels/1",
        None,
        Some(json!({ "name": "无权" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    for token in [&u2_token, &u4_token, &u3_token] {
        let (status, body) = send(
            &app,
            "PUT",
            "/api/v1/communities/c1/badge-levels/1",
            Some(token),
            Some(json!({ "name": "无权" })),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    }

    // owner 自定义名称（去首尾空白）
    let (status, updated) = send(
        &app,
        "PUT",
        "/api/v1/communities/c1/badge-levels/1",
        Some(&u1_token),
        Some(json!({ "name": "青铜冒险者" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["level"], 1);
    assert_eq!(updated["name"], "青铜冒险者");
    assert_eq!(updated["custom"], true);
    let (status, updated) = send(
        &app,
        "PUT",
        "/api/v1/communities/c1/badge-levels/20",
        Some(&u1_token),
        Some(json!({ "name": "  传说勇士  " })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(updated["name"], "传说勇士");

    // 其他社区互不影响；admin/operator 也可配置
    let (status, c2_five) = send(
        &app,
        "PUT",
        "/api/v1/communities/c2/badge-levels/5",
        Some(&u3_token),
        Some(json!({ "name": "城市探索者" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(c2_five["name"], "城市探索者");
    let (status, _) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c1/members/u2/role",
        Some(&u1_token),
        Some(json!({ "role": "admin" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, admin_set) = send(
        &app,
        "PUT",
        "/api/v1/communities/c1/badge-levels/2",
        Some(&u2_token),
        Some(json!({ "name": "管理员设" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(admin_set["name"], "管理员设");
    let (status, op_set) = send(
        &app,
        "PUT",
        "/api/v1/communities/c2/badge-levels/6",
        Some(&u1_token),
        Some(json!({ "name": "运营设" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(op_set["name"], "运营设");

    // 参数校验
    for path in [
        "/api/v1/communities/c1/badge-levels/0",
        "/api/v1/communities/c1/badge-levels/21",
        "/api/v1/communities/c1/badge-levels/abc",
    ] {
        let (status, _) = send(
            &app,
            "PUT",
            path,
            Some(&u1_token),
            Some(json!({ "name": "x" })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{path}");
    }
    for body in [
        json!({ "name": "" }),
        json!({ "name": "   " }),
        json!({ "name": "名".repeat(31) }),
        json!({ "name": "bad\u{0007}name" }),
        json!({}),
    ] {
        let (status, _) = send(
            &app,
            "PUT",
            "/api/v1/communities/c1/badge-levels/3",
            Some(&u1_token),
            Some(body),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    // 社区改名：默认名称随之变化，自定义名称保持不变
    let (status, renamed) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c1",
        Some(&u1_token),
        Some(json!({ "name": "新 Feel 社区" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{renamed}");
    let (_, levels) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/badge-levels",
        None,
        None,
    )
    .await;
    let list = levels.as_array().unwrap();
    assert_eq!(list[0]["name"], "青铜冒险者");
    assert_eq!(list[0]["custom"], true);
    assert_eq!(list[1]["name"], "管理员设");
    assert_eq!(list[2]["name"], "新 Feel 社区lv3");
    assert_eq!(list[2]["custom"], false);
    assert_eq!(list[3]["name"], "新 Feel 社区lv4");
    assert_eq!(list[19]["name"], "传说勇士");
    // c2 配置不受 c1 改名影响
    let (_, c2_levels) = send(
        &app,
        "GET",
        "/api/v1/communities/c2/badge-levels",
        None,
        None,
    )
    .await;
    let c2_list = c2_levels.as_array().unwrap();
    assert_eq!(c2_list[0]["name"], "城市漫步lv1");
    assert_eq!(c2_list[4]["name"], "城市探索者");
    assert_eq!(c2_list[4]["custom"], true);
    assert_eq!(c2_list[5]["name"], "运营设");

    // 重置：admin 重置 level1 → 默认名；重复重置幂等；operator 重置 c2 level5
    let (status, reset) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/badge-levels/1",
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reset}");
    assert_eq!(reset["level"], 1);
    assert_eq!(reset["name"], "新 Feel 社区lv1");
    assert_eq!(reset["custom"], false);
    let (status, again) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/badge-levels/1",
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(again["custom"], false);
    let (status, reset_c2) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c2/badge-levels/5",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(reset_c2["name"], "城市漫步lv5");
    assert_eq!(reset_c2["custom"], false);
    // 重置权限与非法参数
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/badge-levels/2",
        Some(&u4_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/badge-levels/2",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/badge-levels/21",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/nope/badge-levels/1",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
#[serial]
async fn member_badges_award_display_and_my_badges() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, u1_token) = common::login(&app, "13800000001").await; // c1 owner + 平台 operator
    let (_, u2_token) = common::login(&app, "13800000002").await; // c1 moderator
    let (_, u3_token) = common::login(&app, "13800000003").await; // c2 owner，c1 member
    let (_, u4_token) = common::login(&app, "13800000004").await; // c1/c2 member

    // 默认无徽章（字段存在且为 null）
    let (_, members) = send(&app, "GET", "/api/v1/communities/c1/members", None, None).await;
    for item in members.as_array().unwrap() {
        assert!(item.get("communityBadge").is_some());
        assert!(item["communityBadge"].is_null());
    }

    // 权限：游客 401；普通成员 / 其他社区 owner 403
    let (status, _) = send(
        &app,
        "PUT",
        "/api/v1/communities/c1/members/u4/badge",
        None,
        Some(json!({ "level": 3 })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, body) = send(
        &app,
        "PUT",
        "/api/v1/communities/c1/members/u3/badge",
        Some(&u4_token),
        Some(json!({ "level": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["code"], "forbidden");
    let (status, _) = send(
        &app,
        "PUT",
        "/api/v1/communities/c1/members/u4/badge",
        Some(&u3_token),
        Some(json!({ "level": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // 社区 moderator 授予 u4 3 级（默认名）
    let (status, badge) = send(
        &app,
        "PUT",
        "/api/v1/communities/c1/members/u4/badge",
        Some(&u2_token),
        Some(json!({ "level": 3 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{badge}");
    assert_eq!(badge["level"], 3);
    assert_eq!(badge["name"], "Feel 社区lv3");
    assert!(common::is_iso_utc_millis(
        badge["awardedAt"].as_str().unwrap()
    ));
    let awarded_at = badge["awardedAt"].clone();
    let (_, members) = send(&app, "GET", "/api/v1/communities/c1/members", None, None).await;
    let u4 = member_of(&members, "u4");
    assert_eq!(u4["communityBadge"]["level"], 3);
    assert_eq!(u4["communityBadge"]["name"], "Feel 社区lv3");
    assert_eq!(u4["communityBadge"]["awardedAt"], awarded_at);
    assert!(member_of(&members, "u1")["communityBadge"].is_null());
    assert!(member_of(&members, "u2")["communityBadge"].is_null());

    // 自定义等级名后，已授予徽章名称动态随之变化
    let (status, _) = send(
        &app,
        "PUT",
        "/api/v1/communities/c1/badge-levels/3",
        Some(&u1_token),
        Some(json!({ "name": "青铜徽章" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, members) = send(&app, "GET", "/api/v1/communities/c1/members", None, None).await;
    assert_eq!(
        member_of(&members, "u4")["communityBadge"]["name"],
        "青铜徽章"
    );

    // 重新授予替换等级并刷新 awardedAt；每人每社区仅一枚
    let (status, badge) = send(
        &app,
        "PUT",
        "/api/v1/communities/c1/members/u4/badge",
        Some(&u2_token),
        Some(json!({ "level": 7 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(badge["level"], 7);
    assert_eq!(badge["name"], "Feel 社区lv7");

    // 排行榜嵌套成员同样带徽章
    let (_, ranking) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/leaderboard/members",
        None,
        None,
    )
    .await;
    let ranked_u4 = ranking
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["member"]["user"]["id"] == "u4")
        .unwrap();
    assert_eq!(ranked_u4["member"]["communityBadge"]["level"], 7);
    assert_eq!(
        ranked_u4["member"]["communityBadge"]["name"],
        "Feel 社区lv7"
    );

    // 角色调整响应也返回现有社区徽章
    let (status, changed) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c1/members/u4/role",
        Some(&u1_token),
        Some(json!({ "role": "moderator" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(changed["role"], "moderator");
    assert_eq!(changed["communityBadge"]["level"], 7);
    let (status, _) = send(
        &app,
        "PATCH",
        "/api/v1/communities/c1/members/u4/role",
        Some(&u1_token),
        Some(json!({ "role": "member" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // owner 可授予自己；平台 operator 可跨社区授予；边界等级 20
    let (status, own) = send(
        &app,
        "PUT",
        "/api/v1/communities/c1/members/u1/badge",
        Some(&u1_token),
        Some(json!({ "level": 10 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(own["name"], "Feel 社区lv10");
    let (status, c2_badge) = send(
        &app,
        "PUT",
        "/api/v1/communities/c2/members/u4/badge",
        Some(&u1_token),
        Some(json!({ "level": 4 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(c2_badge["name"], "城市漫步lv4");
    let (status, max_level) = send(
        &app,
        "PUT",
        "/api/v1/communities/c1/members/u3/badge",
        Some(&u2_token),
        Some(json!({ "level": 20 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(max_level["name"], "Feel 社区lv20");

    // 校验：非成员 404；等级越界 400；未知社区 404
    let (status, _) = send(
        &app,
        "PUT",
        "/api/v1/communities/c2/members/u2/badge",
        Some(&u1_token),
        Some(json!({ "level": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    for bad in [0, 21] {
        let (status, _) = send(
            &app,
            "PUT",
            "/api/v1/communities/c1/members/u2/badge",
            Some(&u1_token),
            Some(json!({ "level": bad })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let (status, _) = send(
        &app,
        "PUT",
        "/api/v1/communities/nope/members/u2/badge",
        Some(&u1_token),
        Some(json!({ "level": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // 我的社区徽章
    let (status, mine) = send(
        &app,
        "GET",
        "/api/v1/me/community-badges",
        Some(&u4_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{mine}");
    assert_eq!(mine.as_array().unwrap().len(), 2);
    let c1_badge = mine
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["communityId"] == "c1")
        .unwrap();
    assert_eq!(c1_badge["communityName"], "Feel 社区");
    assert_eq!(c1_badge["level"], 7);
    assert_eq!(c1_badge["name"], "Feel 社区lv7");
    assert!(common::is_iso_utc_millis(
        c1_badge["awardedAt"].as_str().unwrap()
    ));
    let c2_badge = mine
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["communityId"] == "c2")
        .unwrap();
    assert_eq!(c2_badge["communityName"], "城市漫步");
    assert_eq!(c2_badge["level"], 4);
    assert_eq!(c2_badge["name"], "城市漫步lv4");
    // 自定义 c2 4 级名称后我的徽章名称同步
    let (status, _) = send(
        &app,
        "PUT",
        "/api/v1/communities/c2/badge-levels/4",
        Some(&u3_token),
        Some(json!({ "name": "漫步者" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, mine) = send(
        &app,
        "GET",
        "/api/v1/me/community-badges",
        Some(&u4_token),
        None,
    )
    .await;
    let c2_badge = mine
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["communityId"] == "c2")
        .unwrap();
    assert_eq!(c2_badge["name"], "漫步者");
    let (status, _) = send(&app, "GET", "/api/v1/me/community-badges", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // 撤销：游客 401；成员 403；moderator 204；重复 404；operator 可撤销其他社区
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/members/u4/badge",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/members/u4/badge",
        Some(&u4_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/members/u4/badge",
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, members) = send(&app, "GET", "/api/v1/communities/c1/members", None, None).await;
    assert!(member_of(&members, "u4")["communityBadge"].is_null());
    let (_, ranking) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/leaderboard/members",
        None,
        None,
    )
    .await;
    let ranked_u4 = ranking
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["member"]["user"]["id"] == "u4")
        .unwrap();
    assert!(ranked_u4["member"]["communityBadge"].is_null());
    let (_, mine) = send(
        &app,
        "GET",
        "/api/v1/me/community-badges",
        Some(&u4_token),
        None,
    )
    .await;
    assert_eq!(mine.as_array().unwrap().len(), 1);
    assert_eq!(mine[0]["communityId"], "c2");
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/members/u4/badge",
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c2/members/u4/badge",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, mine) = send(
        &app,
        "GET",
        "/api/v1/me/community-badges",
        Some(&u4_token),
        None,
    )
    .await;
    assert_eq!(mine.as_array().unwrap().len(), 0);
}

#[tokio::test]
#[serial]
async fn member_badge_cleanup_on_leave_remove_ban_delete() {
    let Some((pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, u1_token) = common::login(&app, "13800000001").await;
    let (_, u2_token) = common::login(&app, "13800000002").await;
    let (_, u3_token) = common::login(&app, "13800000003").await;
    let (_, u4_token) = common::login(&app, "13800000004").await;

    // 移除成员：清理徽章，重新加入后不再保留
    let (status, _) = send(
        &app,
        "PUT",
        "/api/v1/communities/c1/members/u4/badge",
        Some(&u1_token),
        Some(json!({ "level": 5 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/members/u4",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, mine) = send(
        &app,
        "GET",
        "/api/v1/me/community-badges",
        Some(&u4_token),
        None,
    )
    .await;
    assert_eq!(mine.as_array().unwrap().len(), 0);
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/join",
        Some(&u4_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, members) = send(&app, "GET", "/api/v1/communities/c1/members", None, None).await;
    assert!(member_of(&members, "u4")["communityBadge"].is_null());

    // 主动退出：清理徽章，重新加入后不再保留
    let (status, _) = send(
        &app,
        "PUT",
        "/api/v1/communities/c1/members/u4/badge",
        Some(&u2_token),
        Some(json!({ "level": 6 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/join",
        Some(&u4_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, mine) = send(
        &app,
        "GET",
        "/api/v1/me/community-badges",
        Some(&u4_token),
        None,
    )
    .await;
    assert_eq!(mine.as_array().unwrap().len(), 0);
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/join",
        Some(&u4_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, members) = send(&app, "GET", "/api/v1/communities/c1/members", None, None).await;
    assert!(member_of(&members, "u4")["communityBadge"].is_null());

    // 封禁：清理徽章，解封重新加入后不再保留
    let (status, _) = send(
        &app,
        "PUT",
        "/api/v1/communities/c1/members/u3/badge",
        Some(&u2_token),
        Some(json!({ "level": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/bans",
        Some(&u1_token),
        Some(json!({ "userId": "u3", "reason": "清理测试" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/bans/u3",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/join",
        Some(&u3_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, members) = send(&app, "GET", "/api/v1/communities/c1/members", None, None).await;
    assert!(member_of(&members, "u3")["communityBadge"].is_null());
    let (_, mine) = send(
        &app,
        "GET",
        "/api/v1/me/community-badges",
        Some(&u3_token),
        None,
    )
    .await;
    assert_eq!(mine.as_array().unwrap().len(), 0);

    // 账号注销：删除其所有社区徽章
    let (status, _) = send(
        &app,
        "PUT",
        "/api/v1/communities/c2/members/u4/badge",
        Some(&u1_token),
        Some(json!({ "level": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send(&app, "DELETE", "/api/v1/me", Some(&u4_token), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let remaining: i64 =
        sqlx::query_scalar("SELECT count(*) FROM community_member_badges WHERE user_id = 'u4'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(remaining, 0);

    // 非本社区管理角色无权授予（平台 moderator 也不越过社区权限）
    let (status, _) = send(
        &app,
        "PUT",
        "/api/v1/communities/c2/members/u3/badge",
        Some(&u2_token),
        Some(json!({ "level": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

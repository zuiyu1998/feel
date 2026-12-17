//! 社区贡献经验自动升级与自动发徽章集成测试（契约 v5.7）。

mod common;

use axum::http::StatusCode;
use common::{send, setup};
use serde_json::{Value, json};
use serial_test::serial;

async fn member_badge(app: &axum::Router, community_id: &str, token: &str, user_id: &str) -> Value {
    let (_, members) = send(
        app,
        "GET",
        &format!("/api/v1/communities/{community_id}/members"),
        Some(token),
        None,
    )
    .await;
    members
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["user"]["id"] == user_id)
        .unwrap_or_else(|| panic!("missing member {user_id}"))["communityBadge"]
        .clone()
}

async fn publish_work(
    app: &axum::Router,
    token: &str,
    title: &str,
    community_id: Option<&str>,
) -> String {
    let mut body = json!({
        "title": title,
        "body": "经验测试正文",
        "kind": "article",
        "coverColor": "#FDE68A"
    });
    if let Some(community_id) = community_id {
        body["communityId"] = json!(community_id);
    }
    let (status, work) = send(app, "POST", "/api/v1/works", Some(token), Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{work}");
    let work_id = work["id"].as_str().unwrap().to_owned();
    let (status, published) = send(
        app,
        "POST",
        &format!("/api/v1/works/{work_id}/publish"),
        Some(token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{published}");
    work_id
}

async fn xp_of(app: &axum::Router, community_id: &str, user_id: &str) -> Value {
    let (status, body) = send(
        app,
        "GET",
        &format!("/api/v1/communities/{community_id}/members/{user_id}/xp"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body
}

#[tokio::test]
#[serial]
async fn xp_endpoint_defaults_and_validation() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    // 无贡献记录成员默认：0 经验、Lv1、下一级 300、updatedAt null
    let xp = xp_of(&app, "c1", "u4").await;
    assert_eq!(xp["communityId"], "c1");
    assert_eq!(xp["userId"], "u4");
    assert_eq!(xp["xp"], 0);
    assert_eq!(xp["level"], 1);
    assert_eq!(xp["nextLevelXp"], 300);
    assert!(xp["updatedAt"].is_null());
    let xp = xp_of(&app, "c2", "u3").await;
    assert_eq!(xp["xp"], 0);
    assert_eq!(xp["level"], 1);
    assert_eq!(xp["nextLevelXp"], 300);
    assert!(xp["updatedAt"].is_null());

    // 非成员 / 不存在用户 / 未知社区 → 404
    let (status, _) = send(
        &app,
        "GET",
        "/api/v1/communities/c2/members/u1/xp",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/members/u999/xp",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = send(
        &app,
        "GET",
        "/api/v1/communities/nope/members/u4/xp",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // 成员贡献排行榜初始 xp/level 默认值
    let (_, ranking) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/leaderboard/members",
        None,
        None,
    )
    .await;
    for item in ranking.as_array().unwrap() {
        assert_eq!(item["xp"], 0);
        assert_eq!(item["level"], 1);
    }
}

#[tokio::test]
#[serial]
async fn xp_accumulates_from_contributions() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, u1_token) = common::login(&app, "13800000001").await;
    let (_, u2_token) = common::login(&app, "13800000002").await;
    let (_, u3_token) = common::login(&app, "13800000003").await;
    let (_, u4_token) = common::login(&app, "13800000004").await;

    // 发帖：+20 经验 + 当日活跃 +10；首次获得经验自动发放 Lv1 徽章
    let work_id = publish_work(&app, &u4_token, "经验作品", None).await;
    let xp = xp_of(&app, "c1", "u4").await;
    assert_eq!(xp["xp"], 30);
    assert_eq!(xp["level"], 1);
    assert_eq!(xp["nextLevelXp"], 300);
    assert!(common::is_iso_utc_millis(xp["updatedAt"].as_str().unwrap()));
    let badge = member_badge(&app, "c1", &u1_token, "u4").await;
    assert_eq!(badge["level"], 1);
    assert_eq!(badge["name"], "Feel 社区lv1");
    let awarded_at = badge["awardedAt"].clone();
    let (_, mine) = send(
        &app,
        "GET",
        "/api/v1/me/community-badges",
        Some(&u4_token),
        None,
    )
    .await;
    assert_eq!(mine.as_array().unwrap().len(), 1);
    assert_eq!(mine[0]["communityId"], "c1");
    assert_eq!(mine[0]["level"], 1);

    // 评论：+5 经验；同日活跃不重复计；徽章未升级不刷新 awardedAt
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/works/a1/comments",
        Some(&u4_token),
        Some(json!({ "body": "经验评论一" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let xp = xp_of(&app, "c1", "u4").await;
    assert_eq!(xp["xp"], 35);
    let badge = member_badge(&app, "c1", &u1_token, "u4").await;
    assert_eq!(badge["level"], 1);
    assert_eq!(badge["awardedAt"], awarded_at);

    // 作品获赞：作者 +5；点赞者首次互动活跃 +10 并自动发 Lv1 徽章
    let (status, liked) = send(
        &app,
        "PUT",
        &format!("/api/v1/works/{work_id}/like"),
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{liked}");
    assert_eq!(liked["liked"], true);
    assert_eq!(xp_of(&app, "c1", "u4").await["xp"], 40);
    let xp_u1 = xp_of(&app, "c1", "u1").await;
    assert_eq!(xp_u1["xp"], 10);
    assert_eq!(xp_u1["level"], 1);
    let u1_badge = member_badge(&app, "c1", &u1_token, "u1").await;
    assert_eq!(u1_badge["level"], 1);
    assert_eq!(u1_badge["name"], "Feel 社区lv1");

    // 自赞不计获赞经验
    let (status, _) = send(
        &app,
        "PUT",
        &format!("/api/v1/works/{work_id}/like"),
        Some(&u4_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(xp_of(&app, "c1", "u4").await["xp"], 40);

    // u2 点赞 +5；取消再点赞不重复计经验
    let (status, _) = send(
        &app,
        "PUT",
        &format!("/api/v1/works/{work_id}/like"),
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(xp_of(&app, "c1", "u4").await["xp"], 45);
    let xp_u2 = xp_of(&app, "c1", "u2").await;
    assert_eq!(xp_u2["xp"], 10);
    let (status, _) = send(
        &app,
        "PUT",
        &format!("/api/v1/works/{work_id}/like"),
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(xp_of(&app, "c1", "u4").await["xp"], 45);
    assert_eq!(xp_of(&app, "c1", "u2").await["xp"], 10);
    let (status, _) = send(
        &app,
        "PUT",
        &format!("/api/v1/works/{work_id}/like"),
        Some(&u2_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(xp_of(&app, "c1", "u4").await["xp"], 45);
    assert_eq!(xp_of(&app, "c1", "u2").await["xp"], 10);

    // 他人评论：评论者 u3 +5 评论 +10 活跃 = 15；作品作者经验不变
    let (status, _) = send(
        &app,
        "POST",
        &format!("/api/v1/works/{work_id}/comments"),
        Some(&u3_token),
        Some(json!({ "body": "别人的评论" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let xp_u3 = xp_of(&app, "c1", "u3").await;
    assert_eq!(xp_u3["xp"], 15);
    assert_eq!(member_badge(&app, "c1", &u1_token, "u3").await["level"], 1);
    assert_eq!(xp_of(&app, "c1", "u4").await["xp"], 45);

    // 非社区成员评论不获得经验、不自动发徽章
    let (new_id, new_token) = common::register(&app, "13800007799", "路过用户").await;
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c2/join",
        Some(&new_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/join",
        Some(&new_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/works/a1/comments",
        Some(&new_token),
        Some(json!({ "body": "非成员评论" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, _) = send(
        &app,
        "GET",
        &format!("/api/v1/communities/c1/members/{new_id}/xp"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, mine) = send(
        &app,
        "GET",
        "/api/v1/me/community-badges",
        Some(&new_token),
        None,
    )
    .await;
    assert_eq!(mine.as_array().unwrap().len(), 0);
}

#[tokio::test]
#[serial]
async fn xp_level_up_auto_badge_and_manual_override() {
    let Some((pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, u1_token) = common::login(&app, "13800000001").await;
    let (_, u4_token) = common::login(&app, "13800000004").await;

    // 先产生经验记录与 Lv1 自动徽章
    publish_work(&app, &u4_token, "升级测试作品", None).await;
    assert_eq!(xp_of(&app, "c1", "u4").await["xp"], 30);
    assert_eq!(member_badge(&app, "c1", &u1_token, "u4").await["level"], 1);

    // 置为 299 经验后评论 +5（活跃已计过）→ 304 经验升 Lv2，自动更新徽章 Lv2
    sqlx::query(
        "UPDATE community_member_xp SET xp = 299, level = 1 \
         WHERE community_id = 'c1' AND user_id = 'u4'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/works/a1/comments",
        Some(&u4_token),
        Some(json!({ "body": "升到二级" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let xp = xp_of(&app, "c1", "u4").await;
    assert_eq!(xp["xp"], 304);
    assert_eq!(xp["level"], 2);
    assert_eq!(xp["nextLevelXp"], 900);
    let badge = member_badge(&app, "c1", &u1_token, "u4").await;
    assert_eq!(badge["level"], 2);
    assert_eq!(badge["name"], "Feel 社区lv2");
    // 排行榜嵌套成员徽章与自身 xp/level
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
    assert_eq!(ranked_u4["member"]["communityBadge"]["level"], 2);
    assert_eq!(ranked_u4["xp"], 304);
    assert_eq!(ranked_u4["level"], 2);

    // 手动授予更高等级 Lv5：后续经验（仍 Lv2）不降级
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
        "POST",
        "/api/v1/works/a1/comments",
        Some(&u4_token),
        Some(json!({ "body": "保持手动等级" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(xp_of(&app, "c1", "u4").await["xp"], 309);
    let badge = member_badge(&app, "c1", &u1_token, "u4").await;
    assert_eq!(badge["level"], 5);
    assert_eq!(badge["name"], "Feel 社区lv5");

    // 895 → 评论到 900 升 Lv3，仍低于手动 Lv5
    sqlx::query(
        "UPDATE community_member_xp SET xp = 895, level = 2 \
         WHERE community_id = 'c1' AND user_id = 'u4'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/works/a1/comments",
        Some(&u4_token),
        Some(json!({ "body": "升到三级" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let xp = xp_of(&app, "c1", "u4").await;
    assert_eq!(xp["xp"], 900);
    assert_eq!(xp["level"], 3);
    assert_eq!(xp["nextLevelXp"], 2700);
    assert_eq!(member_badge(&app, "c1", &u1_token, "u4").await["level"], 5);

    // 13995 → 评论到 14000 升 Lv6，超过手动 Lv5 → 自动更新徽章 Lv6
    sqlx::query(
        "UPDATE community_member_xp SET xp = 13995, level = 5 \
         WHERE community_id = 'c1' AND user_id = 'u4'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/works/a1/comments",
        Some(&u4_token),
        Some(json!({ "body": "升到六级" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let xp = xp_of(&app, "c1", "u4").await;
    assert_eq!(xp["xp"], 14000);
    assert_eq!(xp["level"], 6);
    assert_eq!(xp["nextLevelXp"], 23000);
    let badge = member_badge(&app, "c1", &u1_token, "u4").await;
    assert_eq!(badge["level"], 6);
    assert_eq!(badge["name"], "Feel 社区lv6");

    // 满级 20：354995 → 评论到 355000 升 Lv20，nextLevelXp 为 null；自动徽章覆盖低等级
    sqlx::query(
        "UPDATE community_member_xp SET xp = 354995, level = 19 \
         WHERE community_id = 'c1' AND user_id = 'u4'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let (status, _) = send(
        &app,
        "PUT",
        "/api/v1/communities/c1/members/u4/badge",
        Some(&u1_token),
        Some(json!({ "level": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/works/a1/comments",
        Some(&u4_token),
        Some(json!({ "body": "升到二十级" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let xp = xp_of(&app, "c1", "u4").await;
    assert_eq!(xp["xp"], 355000);
    assert_eq!(xp["level"], 20);
    assert!(xp["nextLevelXp"].is_null());
    let badge = member_badge(&app, "c1", &u1_token, "u4").await;
    assert_eq!(badge["level"], 20);
    assert_eq!(badge["name"], "Feel 社区lv20");
    let awarded_at = badge["awardedAt"].clone();
    // 满级后继续获得经验：等级与徽章保持 Lv20，不刷新 awardedAt
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/works/a1/comments",
        Some(&u4_token),
        Some(json!({ "body": "满级后继续" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let xp = xp_of(&app, "c1", "u4").await;
    assert_eq!(xp["xp"], 355005);
    assert_eq!(xp["level"], 20);
    assert!(xp["nextLevelXp"].is_null());
    let badge = member_badge(&app, "c1", &u1_token, "u4").await;
    assert_eq!(badge["level"], 20);
    assert_eq!(badge["awardedAt"], awarded_at);
}

#[tokio::test]
#[serial]
async fn xp_cleanup_on_leave_remove_ban_delete() {
    let Some((pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, u1_token) = common::login(&app, "13800000001").await;
    let (_, u4_token) = common::login(&app, "13800000004").await;

    // 退出社区：清理经验、流水与徽章；重新加入从 0 开始
    publish_work(&app, &u4_token, "退出前作品", None).await;
    assert_eq!(xp_of(&app, "c1", "u4").await["xp"], 30);
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/join",
        Some(&u4_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/members/u4/xp",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let xp_rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM community_member_xp WHERE community_id = 'c1' AND user_id = 'u4'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let event_rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM community_xp_events WHERE community_id = 'c1' AND user_id = 'u4'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((xp_rows, event_rows), (0, 0));
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/join",
        Some(&u4_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let xp = xp_of(&app, "c1", "u4").await;
    assert_eq!(xp["xp"], 0);
    assert_eq!(xp["level"], 1);
    assert!(xp["updatedAt"].is_null());
    assert!(member_badge(&app, "c1", &u1_token, "u4").await.is_null());

    // 封禁：清理经验与徽章；解封重新加入后从 0 开始
    publish_work(&app, &u4_token, "封禁前作品", Some("c1")).await;
    assert_eq!(xp_of(&app, "c1", "u4").await["xp"], 30);
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/bans",
        Some(&u1_token),
        Some(json!({ "userId": "u4", "reason": "经验清理" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/members/u4/xp",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let remaining: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM community_member_xp WHERE community_id = 'c1' AND user_id = 'u4') \
              + (SELECT count(*) FROM community_xp_events WHERE community_id = 'c1' AND user_id = 'u4')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(remaining, 0);
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/bans/u4",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = send(
        &app,
        "POST",
        "/api/v1/communities/c1/join",
        Some(&u4_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let xp = xp_of(&app, "c1", "u4").await;
    assert_eq!(xp["xp"], 0);
    assert_eq!(xp["level"], 1);

    // 移除成员：u3 在 c1 发布后由 u1 移除，经验清理
    let (_, u3_token) = common::login(&app, "13800000003").await;
    publish_work(&app, &u3_token, "被移除前作品", Some("c1")).await;
    assert_eq!(xp_of(&app, "c1", "u3").await["xp"], 30);
    let (status, _) = send(
        &app,
        "DELETE",
        "/api/v1/communities/c1/members/u3",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/members/u3/xp",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let remaining: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM community_member_xp WHERE community_id = 'c1' AND user_id = 'u3') \
              + (SELECT count(*) FROM community_xp_events WHERE community_id = 'c1' AND user_id = 'u3')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(remaining, 0);

    // 账号注销：清理全部经验、流水与徽章
    publish_work(&app, &u4_token, "注销前作品", Some("c1")).await;
    assert_eq!(xp_of(&app, "c1", "u4").await["xp"], 30);
    let (status, _) = send(&app, "DELETE", "/api/v1/me", Some(&u4_token), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let leftovers: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM community_member_xp WHERE user_id = 'u4') \
              + (SELECT count(*) FROM community_xp_events WHERE user_id = 'u4') \
              + (SELECT count(*) FROM community_member_badges WHERE user_id = 'u4')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(leftovers, 0);
}

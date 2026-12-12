//! M2 集成测试：社区列表、推荐排序、作品详情、UV、收藏、点赞。
//!
//! 依赖演示数据：4 位用户（u1..u4，手机号 13800000001..4）、
//! 5 篇已发布作品（a1 / v2 / a2 / v1 / a3）、1 篇草稿（a4）。

mod common;

use axum::http::StatusCode;
use common::{ids, send, setup};
use serial_test::serial;

async fn stats(app: &axum::Router, token: Option<&str>, work_id: &str) -> serde_json::Value {
    let (status, body) = send(app, "GET", &format!("/api/v1/works/{work_id}"), token, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["stats"].clone()
}

#[tokio::test]
#[serial]
async fn community_works_lists_published_newest_first() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (status, body) = send(&app, "GET", "/api/v1/community/works", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(ids(&body), ["a1", "v2", "a2", "v1", "a3"]);

    for work in body.as_array().unwrap() {
        assert_eq!(work["status"], "published");
        assert!(
            common::is_iso_utc_millis(work["publishedAt"].as_str().unwrap()),
            "publishedAt 应为 ISO-8601 UTC: {}",
            work["publishedAt"]
        );
        assert!(!work["title"].as_str().unwrap().is_empty());
    }
}

#[tokio::test]
#[serial]
async fn recommended_orders_by_heat_then_publish_time() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (status, body) = send(
        &app,
        "GET",
        "/api/v1/community/works/recommended",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(ids(&body), ["v2", "a1", "a2", "v1", "a3"]);

    // 热度 = uniqueViews + savedBy × 5
    let v2 = stats(&app, None, "v2").await;
    assert_eq!(v2["uniqueViews"], 150);
    assert_eq!(v2["savedBy"], 1);
    let a1 = stats(&app, None, "a1").await;
    assert_eq!(a1["uniqueViews"], 80);
    assert_eq!(a1["savedBy"], 2);
}

#[tokio::test]
#[serial]
async fn work_detail_includes_author_stats_and_viewer_flags() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, token) = common::login(&app, "13800000002").await; // u2 收藏并点赞过 a1
    let (status, body) = send(&app, "GET", "/api/v1/works/a1", Some(&token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["article"]["id"], "a1");
    assert_eq!(body["article"]["kind"], "article");
    assert_eq!(body["author"]["id"], "u1");
    assert_eq!(body["author"]["nickname"], "林间");
    assert_eq!(body["communityName"], "Feel 社区");
    assert_eq!(body["saved"], true);
    assert_eq!(body["liked"], true);

    // 游客不带个人状态
    let (status, guest) = send(&app, "GET", "/api/v1/works/a1", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(guest["saved"], false);
    assert_eq!(guest["liked"], false);
    assert_eq!(guest["stats"]["articleId"], "a1");
}

#[tokio::test]
#[serial]
async fn draft_is_visible_only_to_author() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (status, body) = send(&app, "GET", "/api/v1/works/a4", None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["code"], "not_found");

    let (_, u2_token) = common::login(&app, "13800000002").await; // 作者
    let (status, body) = send(&app, "GET", "/api/v1/works/a4", Some(&u2_token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["article"]["status"], "draft");
    assert!(body["article"]["publishedAt"].is_null());

    let (_, u1_token) = common::login(&app, "13800000001").await; // 其他人
    let (status, _) = send(&app, "GET", "/api/v1/works/a4", Some(&u1_token), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
#[serial]
async fn views_count_once_per_account_per_day() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, token) = common::login(&app, "13800000001").await;
    let (status, first) = send(&app, "POST", "/api/v1/works/a1/views", Some(&token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(first["counted"], true);

    let (status, second) = send(&app, "POST", "/api/v1/works/a1/views", Some(&token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(second["counted"], false, "同账号同天只计一次 UV");

    // 总阅读每次 +1，UV 只 +1
    let after_member = stats(&app, None, "a1").await;
    assert_eq!(after_member["views"], 122);
    assert_eq!(after_member["uniqueViews"], 81);

    // 游客：计入总阅读，但不产生 UV（A-04）
    let (status, guest) = send(&app, "POST", "/api/v1/works/a1/views", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(guest["counted"], false);
    let after_guest = stats(&app, None, "a1").await;
    assert_eq!(after_guest["views"], 123);
    assert_eq!(after_guest["uniqueViews"], 81);
}

#[tokio::test]
#[serial]
async fn save_toggle_keeps_counter_in_sync() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, token) = common::login(&app, "13800000001").await; // u1 已收藏 a2
    assert_eq!(stats(&app, None, "a2").await["savedBy"], 1);

    let (status, body) = send(&app, "PUT", "/api/v1/works/a2/save", Some(&token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["saved"], false);
    assert_eq!(stats(&app, None, "a2").await["savedBy"], 0);

    let (status, body) = send(&app, "PUT", "/api/v1/works/a2/save", Some(&token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["saved"], true);
    assert_eq!(stats(&app, None, "a2").await["savedBy"], 1);

    // 详情里的当前用户状态跟随变化
    let (_, detail) = send(&app, "GET", "/api/v1/works/a2", Some(&token), None).await;
    assert_eq!(detail["saved"], true);
}

#[tokio::test]
#[serial]
async fn like_requires_login_and_toggles_counter() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (status, body) = send(&app, "PUT", "/api/v1/works/a1/like", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "like_requires_login");

    let (_, token) = common::login(&app, "13800000001").await; // u1 未点赞 a1
    assert_eq!(stats(&app, None, "a1").await["likes"], 3);

    let (status, body) = send(&app, "PUT", "/api/v1/works/a1/like", Some(&token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["liked"], true);
    assert_eq!(stats(&app, None, "a1").await["likes"], 4);

    let (_, body) = send(&app, "PUT", "/api/v1/works/a1/like", Some(&token), None).await;
    assert_eq!(body["liked"], false);
    assert_eq!(stats(&app, None, "a1").await["likes"], 3);
}

#[tokio::test]
#[serial]
async fn community_members_sorted_and_exclude_self() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (status, guests) = send(&app, "GET", "/api/v1/community/members", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(ids(&guests), ["u1", "u2", "u3", "u4"], "按最近活跃倒序");
    let badge_counts: Vec<i64> = guests
        .as_array()
        .unwrap()
        .iter()
        .map(|member| member["badgeCount"].as_i64().unwrap())
        .collect();
    assert_eq!(
        badge_counts,
        [2, 2, 1, 4],
        "种子派发的徽章数（u1/u2/u3/u4）"
    );
    for member in guests.as_array().unwrap() {
        assert!(member["user"]["nickname"].is_string());
        assert!(common::is_iso_utc_millis(
            member["lastActiveAt"].as_str().unwrap()
        ));
        assert!(common::is_iso_utc_millis(
            member["user"]["lastActiveAt"].as_str().unwrap()
        ));
    }

    let (_, token) = common::login(&app, "13800000001").await;
    let (_, mine) = send(&app, "GET", "/api/v1/community/members", Some(&token), None).await;
    assert_eq!(ids(&mine), ["u2", "u3", "u4"], "不含自己");
}

#[tokio::test]
#[serial]
async fn my_works_requires_login_and_hides_drafts() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (status, body) = send(&app, "GET", "/api/v1/me/works", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "unauthorized");

    let (_, u1_token) = common::login(&app, "13800000001").await;
    let (status, works) = send(&app, "GET", "/api/v1/me/works", Some(&u1_token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(ids(&works), ["a1", "a3"]);

    let (_, u2_token) = common::login(&app, "13800000002").await;
    let (_, works) = send(&app, "GET", "/api/v1/me/works", Some(&u2_token), None).await;
    assert_eq!(ids(&works), ["a2"], "草稿 a4 不出现");
}

#[tokio::test]
#[serial]
async fn unknown_work_is_not_found() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (status, body) = send(&app, "GET", "/api/v1/works/nope", None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["code"], "not_found");

    let (_, token) = common::login(&app, "13800000001").await;
    let (status, _) = send(&app, "POST", "/api/v1/works/nope/views", Some(&token), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, _) = send(&app, "PUT", "/api/v1/works/nope/save", Some(&token), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // 草稿的统计写入同样按不存在处理
    let (status, _) = send(&app, "PUT", "/api/v1/works/a4/like", Some(&token), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

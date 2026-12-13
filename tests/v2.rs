//! v2 集成测试：`WorkSummary`（列表不返回 body，直接带统计）。

mod common;

use axum::http::StatusCode;
use common::{ids, send, setup};
use serde_json::json;
use serial_test::serial;

#[tokio::test]
#[serial]
async fn community_works_returns_summaries_with_stats() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (status, works) = send(&app, "GET", "/api/v1/community/works", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(ids(&works), ["a1", "v2", "a2", "v1", "a3"]);

    let first = &works[0];
    assert!(first["body"].is_null(), "列表不再返回正文");
    assert_eq!(first["title"], "把日子过成一张明信片");
    assert!(
        first["excerpt"]
            .as_str()
            .unwrap()
            .starts_with("周末把旧相机翻出来"),
        "摘要取自正文: {}",
        first["excerpt"]
    );
    assert_eq!(first["stats"]["articleId"], "a1");
    assert_eq!(first["stats"]["views"], 120);
    assert_eq!(first["stats"]["uniqueViews"], 80);
    assert_eq!(first["stats"]["savedBy"], 2);
    assert_eq!(first["stats"]["likes"], 3);
    assert!(common::is_iso_utc_millis(
        first["publishedAt"].as_str().unwrap()
    ));
}

#[tokio::test]
#[serial]
async fn recommended_includes_stats_and_keeps_heat_order() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (status, works) = send(
        &app,
        "GET",
        "/api/v1/community/works/recommended",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(ids(&works), ["v2", "a1", "a2", "v1", "a3"]);

    // 热度 = uniqueViews + savedBy × 5：150 + 5 = 155
    assert_eq!(works[0]["stats"]["uniqueViews"], 150);
    assert_eq!(works[0]["stats"]["savedBy"], 1);
    assert_eq!(works[1]["stats"]["uniqueViews"], 80);
    assert_eq!(works[1]["stats"]["savedBy"], 2);
    assert!(works[0]["body"].is_null());
}

#[tokio::test]
#[serial]
async fn my_works_summary_works_for_drafts_too() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, token) = common::login(&app, "13800000001").await;

    let (status, draft) = send(
        &app,
        "POST",
        "/api/v1/works",
        Some(&token),
        Some(json!({
            "title": "很长的草稿",
            "body": "第一段\n第二段".to_owned() + &"填充".repeat(60),
            "kind": "article",
            "coverColor": "#FDE68A"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let draft_id = draft["id"].as_str().unwrap().to_owned();

    let (_, drafts) = send(
        &app,
        "GET",
        "/api/v1/me/works?status=draft",
        Some(&token),
        None,
    )
    .await;
    assert_eq!(ids(&drafts), [draft_id.as_str()]);
    let summary = &drafts[0];
    assert!(summary["body"].is_null());
    assert_eq!(summary["stats"]["views"], 0, "草稿统计从 0 开始");
    assert_eq!(summary["stats"]["uniqueViews"], 0);
    assert!(
        summary["excerpt"].as_str().unwrap().chars().count() <= 60,
        "摘要不超过 60 字"
    );
    assert!(
        !summary["excerpt"].as_str().unwrap().contains('\n'),
        "摘要里换行折叠为空格"
    );

    // 详情仍返回完整正文
    let (status, detail) = send(
        &app,
        "GET",
        &format!("/api/v1/works/{draft_id}"),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(detail["article"]["body"].as_str().unwrap().contains('\n'));
}

#[tokio::test]
#[serial]
async fn activity_article_payload_unchanged() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (u1_id, u1_token) = common::login(&app, "13800000001").await;
    let (u2_id, u2_token) = common::login(&app, "13800000002").await;
    let (_, _) = send(
        &app,
        "POST",
        &format!("/api/v1/users/{u2_id}/reactions"),
        Some(&u1_token),
        Some(json!({ "kind": "feel" })),
    )
    .await;
    let (_, _) = send(
        &app,
        "POST",
        &format!("/api/v1/users/{u1_id}/reactions"),
        Some(&u2_token),
        Some(json!({ "kind": "feel" })),
    )
    .await;

    let (status, events) = send(&app, "GET", "/api/v1/activity", Some(&u1_token), None).await;
    assert_eq!(status, StatusCode::OK);
    let article = events
        .as_array()
        .unwrap()
        .iter()
        .find(|event| event["kind"] == "article")
        .expect("应有作品事件");
    assert_eq!(article["article"]["id"], "a2");
    assert!(
        article["article"]["excerpt"]
            .as_str()
            .unwrap()
            .contains("批发市场")
    );
    assert_eq!(article["article"]["uniqueViews"], 60);
}

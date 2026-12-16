//! P1 集成测试：草稿列表、keyset 分页、计数核对。

mod common;

use axum::http::StatusCode;
use common::{ids, send, setup};
use feel::jobs::reconcile_stats;
use serde_json::json;
use serial_test::serial;

async fn connect(app: &axum::Router, a_token: &str, a_id: &str, b_token: &str, b_id: &str) {
    let (_, _) = send(
        app,
        "POST",
        &format!("/api/v1/users/{b_id}/reactions"),
        Some(a_token),
        Some(json!({ "kind": "feel" })),
    )
    .await;
    let (_, body) = send(
        app,
        "POST",
        &format!("/api/v1/users/{a_id}/reactions"),
        Some(b_token),
        Some(json!({ "kind": "feel" })),
    )
    .await;
    assert_eq!(body["connected"], true);
}

#[tokio::test]
#[serial]
async fn my_works_supports_status_filter() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, token) = common::login(&app, "13800000001").await;

    // 先建一篇草稿
    let (status, draft) = send(
        &app,
        "POST",
        "/api/v1/works",
        Some(&token),
        Some(json!({ "title": "草稿标题", "body": "正文", "kind": "article", "coverColor": "#FDE68A" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let draft_id = draft["id"].as_str().unwrap().to_owned();

    let (_, published) = send(&app, "GET", "/api/v1/me/works", Some(&token), None).await;
    assert_eq!(ids(&published), ["a1", "a3"], "默认只返回已发布");
    assert!(!published.to_string().contains(&draft_id));

    let (_, drafts) = send(
        &app,
        "GET",
        "/api/v1/me/works?status=draft",
        Some(&token),
        None,
    )
    .await;
    assert_eq!(ids(&drafts), [draft_id.as_str()]);
    assert_eq!(drafts[0]["status"], "draft");

    let (_, all) = send(
        &app,
        "GET",
        "/api/v1/me/works?status=all",
        Some(&token),
        None,
    )
    .await;
    let all_ids = ids(&all);
    assert_eq!(all_ids.len(), 3, "草稿 + 2 篇已发布");
    assert_eq!(all_ids[0], draft_id, "草稿的排序时间是 updated_at，最新");

    let (status, body) = send(
        &app,
        "GET",
        "/api/v1/me/works?status=archived",
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request");
}

#[tokio::test]
#[serial]
async fn community_works_paginates_with_cursor() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (status, first) = send(&app, "GET", "/api/v1/community/works?limit=2", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(ids(&first), ["a1", "v2"]);

    let cursor = first[1]["id"].as_str().unwrap();
    let (status, second) = send(
        &app,
        "GET",
        &format!("/api/v1/community/works?limit=2&cursor={cursor}"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(ids(&second), ["a2", "v1"]);

    let cursor = second[1]["id"].as_str().unwrap();
    let (_, third) = send(
        &app,
        "GET",
        &format!("/api/v1/community/works?limit=2&cursor={cursor}"),
        None,
        None,
    )
    .await;
    assert_eq!(ids(&third), ["a3"], "最后一页不足 limit");

    // 非法 limit 明确报错
    for query in ["limit=0", "limit=51", "limit=null"] {
        let (status, body) = send(
            &app,
            "GET",
            &format!("/api/v1/community/works?{query}"),
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{query}: {body}");
        assert_eq!(body["code"], "invalid_request");
    }

    // 无法解析的游标按「没有更多数据」处理，返回空数组（契约允许任意字符串）
    let (status, body) = send(
        &app,
        "GET",
        "/api/v1/community/works?cursor=not-a-work",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().unwrap().len(), 0);
}

#[tokio::test]
#[serial]
async fn comments_paginate_threads_and_keep_all_replies() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (status, first) = send(&app, "GET", "/api/v1/works/a1/comments?limit=1", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(first.as_array().unwrap().len(), 1);
    assert_eq!(first[0]["comment"]["id"], "c2");

    let cursor = first[0]["comment"]["id"].as_str().unwrap();
    let (_, second) = send(
        &app,
        "GET",
        &format!("/api/v1/works/a1/comments?limit=1&cursor={cursor}"),
        None,
        None,
    )
    .await;
    assert_eq!(second.as_array().unwrap().len(), 1);
    assert_eq!(second[0]["comment"]["id"], "c1");
    assert_eq!(
        ids(&second[0]["replies"]),
        ["c3", "c4"],
        "分页只作用于一级评论，回复完整返回"
    );

    // 不传 limit 仍是全量
    let (_, all) = send(&app, "GET", "/api/v1/works/a1/comments", None, None).await;
    assert_eq!(all.as_array().unwrap().len(), 2);
}

#[tokio::test]
#[serial]
async fn activity_paginates_by_event_id() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (u1_id, u1_token) = common::login(&app, "13800000001").await;
    let (u2_id, u2_token) = common::login(&app, "13800000002").await;
    connect(&app, &u1_token, &u1_id, &u2_token, &u2_id).await;

    let (_, first) = send(
        &app,
        "GET",
        "/api/v1/activity?limit=1",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(first.as_array().unwrap().len(), 1);
    let cursor = first[0]["id"].as_str().unwrap().to_owned();

    let (_, second) = send(
        &app,
        "GET",
        &format!("/api/v1/activity?limit=1&cursor={cursor}"),
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(second.as_array().unwrap().len(), 1);
    assert_ne!(second[0]["id"], first[0]["id"], "游标之后的下一页");

    // 无法解析的游标 → 空页
    let (status, body) = send(
        &app,
        "GET",
        "/api/v1/activity?limit=1&cursor=bogus",
        Some(&u1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().unwrap().len(), 0);
}

#[tokio::test]
#[serial]
async fn reconcile_detects_drift_without_repairing() {
    let Some((pool, _app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let clean = reconcile_stats::run(&pool).await.unwrap();
    assert_eq!(clean.checked, 8, "8 篇作品都有统计行（c1 6 + c2 2）");
    assert_eq!(clean.drifted, 0, "种子数据一致");

    sqlx::query("UPDATE article_stats SET likes = 99 WHERE article_id = 'a1'")
        .execute(&pool)
        .await
        .unwrap();

    let drifted = reconcile_stats::run(&pool).await.unwrap();
    assert_eq!(drifted.drifted, 1);

    let likes: i32 = sqlx::query_scalar("SELECT likes FROM article_stats WHERE article_id = 'a1'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(likes, 99, "只告警，不自动修复");
}

#[tokio::test]
#[serial]
async fn uv_day_honours_configured_timezone() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    // 默认配置是 UTC：同一账号连续两次只计一次 UV
    let (_, token) = common::login(&app, "13800000001").await;
    let (_, first) = send(&app, "POST", "/api/v1/works/a1/views", Some(&token), None).await;
    let (_, second) = send(&app, "POST", "/api/v1/works/a1/views", Some(&token), None).await;
    assert_eq!(first["counted"], true);
    assert_eq!(second["counted"], false);
}

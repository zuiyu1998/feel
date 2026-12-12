//! M5 集成测试：徽章详情、我的徽章、T+1 派发（幂等 / 快照 / 草稿忽略）。

mod common;

use axum::http::StatusCode;
use common::{send, setup};
use feel::jobs::badge_dispatch;
use serial_test::serial;

fn badge_influences(value: &serde_json::Value) -> Vec<i64> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|badge| badge["influence"].as_i64().unwrap())
        .collect()
}

#[tokio::test]
#[serial]
async fn dispatch_is_idempotent_after_seed() {
    let Some((pool, _app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let report = badge_dispatch::dispatch(&pool).await.unwrap();
    assert_eq!(report.granted, 0, "种子派发已覆盖全部命中规则");

    let again = badge_dispatch::dispatch(&pool).await.unwrap();
    assert_eq!(again.granted, 0, "重跑必须幂等");
}

#[tokio::test]
#[serial]
async fn dispatch_awards_new_grants_with_snapshot_and_activity() {
    let Some((pool, _app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    // 让 u3 的作品 v1 跨过 50 / 100 / 150 三条阅读规则
    sqlx::query("UPDATE article_stats SET unique_views = 160 WHERE article_id = 'v1'")
        .execute(&pool)
        .await
        .unwrap();

    let report = badge_dispatch::dispatch(&pool).await.unwrap();
    assert_eq!(report.granted, 3, "u3 应新得三条阅读徽章");

    // 快照写入派发时的统计
    let rows: Vec<(String, i64, i64, i32, String)> = sqlx::query_as(
        "SELECT g.rule_id, g.snapshot_views, g.snapshot_unique_views, g.snapshot_saved_by, g.work_id \
         FROM grants g WHERE g.user_id = 'u3' ORDER BY g.rule_id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 4, "原有 1 条 + 新增 3 条");
    for (rule_id, views, unique_views, saved_by, work_id) in &rows {
        if rule_id.starts_with("r-views") {
            assert_eq!(*views, 60);
            assert_eq!(*unique_views, 160);
            assert_eq!(*saved_by, 2);
            assert_eq!(work_id, "v1", "证据作品为达标作品");
        }
    }

    // 新派发写动态事件
    let events: i64 = sqlx::query_scalar(
        "SELECT count(*)::bigint FROM activity_events WHERE kind = 'badge' AND user_id = 'u3'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(events, 3);

    // 再跑一次不再派发
    let again = badge_dispatch::dispatch(&pool).await.unwrap();
    assert_eq!(again.granted, 0);
}

#[tokio::test]
#[serial]
async fn snapshot_does_not_change_when_stats_grow() {
    let Some((pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    sqlx::query("UPDATE article_stats SET unique_views = 160 WHERE article_id = 'v1'")
        .execute(&pool)
        .await
        .unwrap();
    badge_dispatch::dispatch(&pool).await.unwrap();

    let grant_id: String = sqlx::query_scalar(
        "SELECT id FROM grants WHERE user_id = 'u3' AND rule_id = 'r-views-150'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();

    // 统计继续增长
    sqlx::query("UPDATE article_stats SET unique_views = 500 WHERE article_id = 'v1'")
        .execute(&pool)
        .await
        .unwrap();
    badge_dispatch::dispatch(&pool).await.unwrap();

    let (status, body) = send(
        &app,
        "GET",
        &format!("/api/v1/badges/{grant_id}"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body["snapshot"]["uniqueViews"], 160,
        "快照不可被后续统计改变"
    );
    assert_eq!(body["badge"]["name"], "更远的地方");
    assert_eq!(body["article"]["id"], "v1");
}

#[tokio::test]
#[serial]
async fn drafts_never_get_badges() {
    let Some((pool, _app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    sqlx::query(
        "UPDATE article_stats SET unique_views = 999, saved_by = 999 WHERE article_id = 'a4'",
    )
    .execute(&pool)
    .await
    .unwrap();

    let report = badge_dispatch::dispatch(&pool).await.unwrap();
    assert_eq!(report.granted, 0, "草稿作品不产生徽章");

    let draft_grants: i64 =
        sqlx::query_scalar("SELECT count(*)::bigint FROM grants WHERE work_id = 'a4'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(draft_grants, 0);
}

#[tokio::test]
#[serial]
async fn badge_detail_returns_rule_snapshot_and_article() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (status, body) = send(&app, "GET", "/api/v1/badges/grant-6", None, None).await;
    assert_eq!(status, StatusCode::OK);

    assert_eq!(body["badge"]["grantId"], "grant-6");
    assert_eq!(body["badge"]["name"], "初见");
    assert_eq!(body["badge"]["influence"], 30);
    assert_eq!(body["badge"]["articleId"], "v2");
    assert!(common::is_iso_utc_millis(
        body["badge"]["awardedAt"].as_str().unwrap()
    ));

    assert_eq!(body["rule"]["id"], "r-views-50");
    assert_eq!(body["rule"]["dimension"], "views");
    assert_eq!(body["rule"]["threshold"], 50);
    assert_eq!(body["rule"]["influence"], 30);
    assert!(body["rule"]["description"].as_str().unwrap().contains("50"));

    assert_eq!(body["article"]["id"], "v2");
    assert_eq!(body["article"]["title"], "街角的手风琴");

    assert_eq!(body["snapshot"]["views"], 200);
    assert_eq!(body["snapshot"]["uniqueViews"], 150);
    assert_eq!(body["snapshot"]["savedBy"], 1);
    assert!(common::is_iso_utc_millis(
        body["awardedAt"].as_str().unwrap()
    ));

    let (status, body) = send(&app, "GET", "/api/v1/badges/grant-missing", None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["code"], "not_found");
}

#[tokio::test]
#[serial]
async fn my_badges_requires_login_and_sorted_by_influence() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (status, body) = send(&app, "GET", "/api/v1/me/badges", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "unauthorized");

    let (_, u4_token) = common::login(&app, "13800000004").await;
    let (status, badges) = send(&app, "GET", "/api/v1/me/badges", Some(&u4_token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(badge_influences(&badges), [90, 60, 30, 10]);
    assert_eq!(badges.as_array().unwrap().len(), 4);

    let (_, u1_token) = common::login(&app, "13800000001").await;
    let (_, badges) = send(&app, "GET", "/api/v1/me/badges", Some(&u1_token), None).await;
    assert_eq!(badge_influences(&badges), [30, 10]);
}

#[tokio::test]
#[serial]
async fn badge_detail_survives_work_title_change() {
    let Some((pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    sqlx::query("UPDATE works SET title = '新的标题' WHERE id = 'v2'")
        .execute(&pool)
        .await
        .unwrap();

    let (status, body) = send(&app, "GET", "/api/v1/badges/grant-6", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["article"]["title"], "新的标题");
    assert_eq!(body["snapshot"]["uniqueViews"], 150, "快照不随作品改动变化");
}

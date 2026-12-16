//! 社区迭代 6 集成测试（契约 v5.5）：排行榜时间窗口 window=all|7d|30d。

mod common;

use axum::http::StatusCode;
use common::{send, setup};
use serde_json::Value;
use serial_test::serial;

fn member_order(value: &Value) -> Vec<&str> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["member"]["user"]["id"].as_str().unwrap())
        .collect()
}

fn work_order(value: &Value) -> Vec<&str> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["work"]["id"].as_str().unwrap())
        .collect()
}

fn find_member<'a>(value: &'a Value, user_id: &str) -> &'a Value {
    value
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["member"]["user"]["id"] == user_id)
        .unwrap_or_else(|| panic!("missing {user_id}"))
}

#[tokio::test]
#[serial]
async fn leaderboard_windows_by_time() {
    let Some((pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    // 初始：所有窗口结果一致（种子数据均在 7 天内）
    let (_, members_all) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/leaderboard/members?window=all",
        None,
        None,
    )
    .await;
    assert_eq!(member_order(&members_all), ["u1", "u3", "u2", "u4"]);
    assert_eq!(members_all[0]["score"], 25);
    for window in ["7d", "30d"] {
        let (status, members) = send(
            &app,
            "GET",
            &format!("/api/v1/communities/c1/leaderboard/members?window={window}"),
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(member_order(&members), ["u1", "u3", "u2", "u4"]);
    }
    let (_, works_all) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/leaderboard/works",
        None,
        None,
    )
    .await;
    assert_eq!(work_order(&works_all), ["v2", "a1", "a2", "v1", "a3"]);
    for window in ["all", "7d", "30d"] {
        let (_, works) = send(
            &app,
            "GET",
            &format!("/api/v1/communities/c1/leaderboard/works?window={window}"),
            None,
            None,
        )
        .await;
        assert_eq!(work_order(&works), ["v2", "a1", "a2", "v1", "a3"]);
        assert_eq!(works[1]["score"], 108);
    }

    // 回填时间：a1 发布于 20 天前；评论 c4（u2 在 a1 下）发表于 20 天前
    sqlx::query("UPDATE works SET published_at = now() - interval '20 days' WHERE id = 'a1'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE comments SET created_at = now() - interval '20 days' WHERE id = 'c4'")
        .execute(&pool)
        .await
        .unwrap();

    // 作品榜：7d 排除 a1；30d/all 包含 a1
    let (_, works_7d) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/leaderboard/works?window=7d",
        None,
        None,
    )
    .await;
    assert_eq!(work_order(&works_7d), ["v2", "a2", "v1", "a3"]);
    assert_eq!(works_7d[0]["score"], 159);
    let (_, works_30d) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/leaderboard/works?window=30d",
        None,
        None,
    )
    .await;
    assert_eq!(work_order(&works_30d), ["v2", "a1", "a2", "v1", "a3"]);
    let a1 = works_30d
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["work"]["id"] == "a1")
        .unwrap();
    assert_eq!(a1["score"], 108);
    assert_eq!(a1["commentCount"], 4, "作品榜评论数仍为当前全部评论数");
    // 窗口与 limit 组合、c2 排行
    let (_, works_7d_top) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/leaderboard/works?window=7d&limit=1",
        None,
        None,
    )
    .await;
    assert_eq!(work_order(&works_7d_top), ["v2"]);
    let (_, c2_7d) = send(
        &app,
        "GET",
        "/api/v1/communities/c2/leaderboard/works?window=7d",
        None,
        None,
    )
    .await;
    assert_eq!(work_order(&c2_7d), ["b1", "b2"]);

    // 成员榜 7d：a1 不计入 u1 作品/获赞；c4 不计入 u2 评论
    let (status, members_7d) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/leaderboard/members?window=7d",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{members_7d}");
    assert_eq!(member_order(&members_7d), ["u3", "u1", "u2", "u4"]);
    let u1 = find_member(&members_7d, "u1");
    assert_eq!(u1["score"], 12);
    assert_eq!(u1["workCount"], 1);
    assert_eq!(u1["likesReceived"], 1);
    assert_eq!(u1["commentCount"], 1);
    assert_eq!(u1["rank"], 2);
    let u2 = find_member(&members_7d, "u2");
    assert_eq!(u2["score"], 12);
    assert_eq!(u2["workCount"], 1);
    assert_eq!(u2["likesReceived"], 1);
    assert_eq!(u2["commentCount"], 1);
    let u3 = find_member(&members_7d, "u3");
    assert_eq!(u3["score"], 14);
    assert_eq!(u3["rank"], 1);
    let u4 = find_member(&members_7d, "u4");
    assert_eq!(u4["score"], 12);
    assert_eq!(u4["likesReceived"], 2);
    assert_eq!(u4["commentCount"], 0);

    // 成员榜 30d：20 天前的 a1 与 c4 都计入，恢复 all 结果
    let (_, members_30d) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/leaderboard/members?window=30d",
        None,
        None,
    )
    .await;
    assert_eq!(member_order(&members_30d), ["u1", "u3", "u2", "u4"]);
    let u1 = find_member(&members_30d, "u1");
    assert_eq!(u1["score"], 25);
    assert_eq!(u1["workCount"], 2);
    assert_eq!(u1["likesReceived"], 4);
    assert_eq!(u1["commentCount"], 1);
    let u2 = find_member(&members_30d, "u2");
    assert_eq!(u2["score"], 13);
    assert_eq!(u2["commentCount"], 2);
    let u4 = find_member(&members_30d, "u4");
    assert_eq!(u4["score"], 12);

    // 窗口参数校验
    for path in [
        "/api/v1/communities/c1/leaderboard/members?window=week",
        "/api/v1/communities/c1/leaderboard/members?window=1d",
        "/api/v1/communities/c1/leaderboard/works?window=7D",
    ] {
        let (status, body) = send(&app, "GET", path, None, None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{path}: {body}");
        assert_eq!(body["code"], "invalid_request");
    }
    let (_, empty_window) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/leaderboard/members?window=",
        None,
        None,
    )
    .await;
    assert_eq!(member_order(&empty_window), ["u1", "u3", "u2", "u4"]);
    let (status, _) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/leaderboard/members?window=7d&limit=0",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = send(
        &app,
        "GET",
        "/api/v1/communities/nope/leaderboard/works?window=7d",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
#[serial]
async fn window_excludes_old_works_from_member_contributions() {
    let Some((pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    // v2（u4）发布于 8 天前：7d 窗口作品榜与成员贡献都排除
    sqlx::query("UPDATE works SET published_at = now() - interval '8 days' WHERE id = 'v2'")
        .execute(&pool)
        .await
        .unwrap();

    let (_, works_7d) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/leaderboard/works?window=7d",
        None,
        None,
    )
    .await;
    assert_eq!(work_order(&works_7d), ["a1", "a2", "v1", "a3"]);
    let (_, works_30d) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/leaderboard/works?window=30d",
        None,
        None,
    )
    .await;
    assert_eq!(work_order(&works_30d), ["v2", "a1", "a2", "v1", "a3"]);

    let (_, members_7d) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/leaderboard/members?window=7d",
        None,
        None,
    )
    .await;
    let u4 = find_member(&members_7d, "u4");
    assert_eq!(u4["score"], 0);
    assert_eq!(u4["workCount"], 0);
    assert_eq!(u4["likesReceived"], 0);
    assert_eq!(u4["commentCount"], 0);
    assert_eq!(u4["rank"], 4);
    // 其他成员不受影响
    assert_eq!(member_order(&members_7d), ["u1", "u3", "u2", "u4"]);
    assert_eq!(find_member(&members_7d, "u1")["score"], 25);

    let (_, members_30d) = send(
        &app,
        "GET",
        "/api/v1/communities/c1/leaderboard/members?window=30d",
        None,
        None,
    )
    .await;
    let u4 = find_member(&members_30d, "u4");
    assert_eq!(u4["score"], 12);
    assert_eq!(u4["workCount"], 1);
    assert_eq!(u4["likesReceived"], 2);
    assert_eq!(u4["rank"], 4);

    // c2 成员榜 7d：两位成员作品均在 7 天内
    let (_, c2_members) = send(
        &app,
        "GET",
        "/api/v1/communities/c2/leaderboard/members?window=7d",
        None,
        None,
    )
    .await;
    assert_eq!(member_order(&c2_members), ["u3", "u4"]);
    assert_eq!(c2_members[0]["score"], 10);
    assert_eq!(c2_members[1]["score"], 10);
}

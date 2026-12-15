//! 存储层约束测试（方案 B）：扩展表与 kind 一致性、时长与问题指向的 DB 级约束。

mod common;

use common::{send, setup};
use serde_json::{Value, json};
use serial_test::serial;

async fn create_work(app: &axum::Router, token: &str, body: Value) -> Value {
    let (status, work) = send(app, "POST", "/api/v1/works", Some(token), Some(body)).await;
    assert_eq!(status, axum::http::StatusCode::CREATED, "{work}");
    work
}

#[tokio::test]
#[serial]
async fn extension_tables_enforce_kind_and_value_constraints() {
    let Some((pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, token) = common::login(&app, "13800000001").await;

    // 文章 + 视频扩展行 → 复合外键拒绝
    let article = create_work(
        &app,
        &token,
        json!({ "title": "文章", "body": "正文", "kind": "article", "coverColor": "#FDE68A" }),
    )
    .await;
    let aid = article["id"].as_str().unwrap().to_owned();
    let wrong_video =
        sqlx::query("INSERT INTO work_videos (work_id, duration_seconds) VALUES ($1, 10)")
            .bind(&aid)
            .execute(&pool)
            .await;
    assert!(wrong_video.is_err(), "非视频作品不能有视频扩展行\n");

    // 视频 + duration 0 → CHECK 拒绝
    let video = create_work(
        &app,
        &token,
        json!({
            "title": "视频",
            "body": "正文",
            "kind": "video",
            "coverColor": "#FDE68A",
            "durationSeconds": 30
        }),
    )
    .await;
    let vid = video["id"].as_str().unwrap().to_owned();
    let zero = sqlx::query("UPDATE work_videos SET duration_seconds = 0 WHERE work_id = $1")
        .bind(&vid)
        .execute(&pool)
        .await;
    assert!(zero.is_err(), "duration_seconds 必须 > 0\n");

    // 问题扩展行：问题没有视频/回答扩展行
    let question = create_work(
        &app,
        &token,
        json!({ "title": "问题", "body": "正文", "kind": "question", "coverColor": "#FDE68A" }),
    )
    .await;
    let qid = question["id"].as_str().unwrap().to_owned();
    let answer_row = sqlx::query("INSERT INTO work_answers (work_id, question_id) VALUES ($1, $2)")
        .bind(&aid)
        .bind(&qid)
        .execute(&pool)
        .await;
    assert!(answer_row.is_err(), "非回答作品不能有回答扩展行\n");

    // 回答指向文章 → question 复合外键拒绝
    let answer = create_work(
        &app,
        &token,
        json!({
            "title": "回答",
            "body": "正文",
            "kind": "answer",
            "coverColor": "#FDE68A",
            "questionId": qid
        }),
    )
    .await;
    let ans_id = answer["id"].as_str().unwrap().to_owned();
    let bad_question = sqlx::query("UPDATE work_answers SET question_id = $2 WHERE work_id = $1")
        .bind(&ans_id)
        .bind(&aid)
        .execute(&pool)
        .await;
    assert!(bad_question.is_err(), "回答的问题必须是 question 类型\n");

    // 正常创建时扩展行落库，且基表已无类型专属列
    let stored: String =
        sqlx::query_scalar("SELECT question_id FROM work_answers WHERE work_id = $1")
            .bind(&ans_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(stored, qid);

    let video_duration: i32 =
        sqlx::query_scalar("SELECT duration_seconds FROM work_videos WHERE work_id = $1")
            .bind(&vid)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(video_duration, 30);

    let article_has_video: i64 =
        sqlx::query_scalar("SELECT count(*) FROM work_videos WHERE work_id = $1")
            .bind(&aid)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(article_has_video, 0);

    // 基表列已移除
    let dropped: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM information_schema.columns \
         WHERE table_name = 'works' AND column_name IN ('duration_seconds', 'question_id')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        dropped, 0,
        "works 基表不应再有 duration_seconds / question_id"
    );
}

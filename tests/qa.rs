//! 问答集成测试（契约 v4.7）：question / answer 作品类型、questionId 校验、回答列表。

mod common;

use axum::http::StatusCode;
use common::{send, setup};
use serde_json::{Value, json};
use serial_test::serial;

async fn login(app: &axum::Router, phone: &str) -> String {
    common::login(app, phone).await.1
}

async fn create(app: &axum::Router, token: &str, body: Value) -> (StatusCode, Value) {
    send(app, "POST", "/api/v1/works", Some(token), Some(body)).await
}

async fn publish(app: &axum::Router, token: &str, id: &str) -> Value {
    let (status, work) = send(
        app,
        "POST",
        &format!("/api/v1/works/{id}/publish"),
        Some(token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{work}");
    work
}

#[tokio::test]
#[serial]
async fn question_and_answer_flow() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let token = login(&app, "13800000001").await;

    // 创建提问（草稿），与文章同属作品
    let (status, question) = create(
        &app,
        &token,
        json!({
            "title": "怎么系统学习 Rust",
            "body": "想从零开始……",
            "kind": "question",
            "coverColor": "#FDE68A"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{question}");
    assert_eq!(question["kind"], "question");
    assert_eq!(question["status"], "draft");
    assert!(question["questionId"].is_null());
    let qid = question["id"].as_str().unwrap().to_owned();

    // 发布问题
    let published = publish(&app, &token, &qid).await;
    assert_eq!(published["status"], "published");

    // 回答必须提供 questionId
    let (status, body) = create(
        &app,
        &token,
        json!({
            "title": "先读官方书",
            "body": "rust book……",
            "kind": "answer",
            "coverColor": "#FDE68A"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request");

    // 创建回答并发布
    let (status, answer) = create(
        &app,
        &token,
        json!({
            "title": "先读官方书",
            "body": "rust book……",
            "kind": "answer",
            "coverColor": "#FDE68A",
            "questionId": qid
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{answer}");
    assert_eq!(answer["kind"], "answer");
    assert_eq!(answer["questionId"], qid);
    let aid = answer["id"].as_str().unwrap().to_owned();
    publish(&app, &token, &aid).await;

    // 问题详情返回 questionId = null
    let (status, detail) = send(&app, "GET", &format!("/api/v1/works/{qid}"), None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["article"]["kind"], "question");
    assert!(detail["article"]["questionId"].is_null());

    // 回答详情带 questionId
    let (status, detail) = send(&app, "GET", &format!("/api/v1/works/{aid}"), None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["article"]["kind"], "answer");
    assert_eq!(detail["article"]["questionId"], qid);

    // 回答列表：游客可读，返回 WorkSummary
    let (status, answers) = send(
        &app,
        "GET",
        &format!("/api/v1/works/{qid}/answers"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{answers}");
    let items = answers.as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], aid);
    assert_eq!(items[0]["kind"], "answer");
    assert_eq!(items[0]["questionId"], qid);
    assert!(items[0]["body"].is_null(), "列表应为 WorkSummary 不含正文");
    assert!(items[0]["stats"]["views"].is_number());

    // 问题与回答都出现在社区作品列表
    let (_, community) = send(&app, "GET", "/api/v1/community/works", None, None).await;
    let text = community.to_string();
    assert!(text.contains(&qid));
    assert!(text.contains(&aid));

    // 非问题 / 不存在的 id → 404
    let (status, _) = send(&app, "GET", "/api/v1/works/a1/answers", None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = send(&app, "GET", "/api/v1/works/w_nope/answers", None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
#[serial]
async fn question_id_validation() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let token = login(&app, "13800000001").await;

    // 回答指向不存在的问题 → 400
    let (status, body) = create(
        &app,
        &token,
        json!({
            "title": "回答",
            "body": "正文",
            "kind": "answer",
            "coverColor": "#FDE68A",
            "questionId": "w_nope"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request");

    // 回答指向非问题作品（种子文章 a1）→ 400
    let (status, body) = create(
        &app,
        &token,
        json!({
            "title": "回答",
            "body": "正文",
            "kind": "answer",
            "coverColor": "#FDE68A",
            "questionId": "a1"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request");

    // 非回答类型不接受 questionId
    for kind in ["article", "question", "video"] {
        let mut body = json!({
            "title": "标题",
            "body": "正文",
            "kind": kind,
            "coverColor": "#FDE68A",
            "questionId": "a1"
        });
        if kind == "video" {
            body["durationSeconds"] = json!(30);
        }
        let (status, response) = create(&app, &token, body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "kind={kind}: {response}");
        assert_eq!(response["code"], "invalid_request");
    }

    // 问题不接受 durationSeconds
    let (status, body) = create(
        &app,
        &token,
        json!({
            "title": "问题",
            "body": "正文",
            "kind": "question",
            "coverColor": "#FDE68A",
            "durationSeconds": 10
        }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "invalid_request");
}

#[tokio::test]
#[serial]
async fn answers_paginate_by_published_time() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let token = login(&app, "13800000001").await;
    let (_, question) = create(
        &app,
        &token,
        json!({
            "title": "分页问题",
            "body": "正文",
            "kind": "question",
            "coverColor": "#FDE68A"
        }),
    )
    .await;
    let qid = question["id"].as_str().unwrap().to_owned();
    publish(&app, &token, &qid).await;

    let mut answer_ids = Vec::new();
    for index in 0..3 {
        let (status, answer) = create(
            &app,
            &token,
            json!({
                "title": format!("回答 {index}"),
                "body": "正文",
                "kind": "answer",
                "coverColor": "#FDE68A",
                "questionId": qid
            }),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        let id = answer["id"].as_str().unwrap().to_owned();
        publish(&app, &token, &id).await;
        answer_ids.push(id);
    }

    // 第一页 2 条
    let (status, first) = send(
        &app,
        "GET",
        &format!("/api/v1/works/{qid}/answers?limit=2"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let first = first.as_array().unwrap().clone();
    assert_eq!(first.len(), 2);
    let cursor = first.last().unwrap()["id"].as_str().unwrap().to_owned();

    // 第二页 1 条，不重复
    let (status, second) = send(
        &app,
        "GET",
        &format!("/api/v1/works/{qid}/answers?limit=2&cursor={cursor}"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let second = second.as_array().unwrap().clone();
    assert_eq!(second.len(), 1);
    let first_ids: Vec<&str> = first
        .iter()
        .map(|item| item["id"].as_str().unwrap())
        .collect();
    assert!(!first_ids.contains(&second[0]["id"].as_str().unwrap()));
    assert_eq!(first_ids.len() + second.len(), 3);

    // 草稿回答不出现在列表
    let (_, draft) = create(
        &app,
        &token,
        json!({
            "title": "草稿回答",
            "body": "正文",
            "kind": "answer",
            "coverColor": "#FDE68A",
            "questionId": qid
        }),
    )
    .await;
    let draft_id = draft["id"].as_str().unwrap().to_owned();
    let (_, all) = send(
        &app,
        "GET",
        &format!("/api/v1/works/{qid}/answers?limit=50"),
        None,
        None,
    )
    .await;
    assert!(!all.to_string().contains(&draft_id));

    // 未知游标 → 空数组
    let (status, empty) = send(
        &app,
        "GET",
        &format!("/api/v1/works/{qid}/answers?cursor=w_nope"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(empty.as_array().unwrap().len(), 0);
}

#[tokio::test]
#[serial]
async fn deleting_question_soft_deletes_its_answers() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let token = login(&app, "13800000001").await;
    let (_, question) = create(
        &app,
        &token,
        json!({
            "title": "将被删除的问题",
            "body": "正文",
            "kind": "question",
            "coverColor": "#FDE68A"
        }),
    )
    .await;
    let qid = question["id"].as_str().unwrap().to_owned();
    publish(&app, &token, &qid).await;

    let (_, answer) = create(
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
    let aid = answer["id"].as_str().unwrap().to_owned();
    publish(&app, &token, &aid).await;

    // 删除问题
    let (status, _) = send(
        &app,
        "DELETE",
        &format!("/api/v1/works/{qid}"),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // 回答一并不可见
    let (status, _) = send(&app, "GET", &format!("/api/v1/works/{aid}"), None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = send(
        &app,
        "GET",
        &format!("/api/v1/works/{qid}/answers"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, community) = send(&app, "GET", "/api/v1/community/works", None, None).await;
    assert!(!community.to_string().contains(&aid));

    // 问题下架不影响回答可见性
    let (_, question2) = create(
        &app,
        &token,
        json!({
            "title": "下架的问题",
            "body": "正文",
            "kind": "question",
            "coverColor": "#FDE68A"
        }),
    )
    .await;
    let qid2 = question2["id"].as_str().unwrap().to_owned();
    publish(&app, &token, &qid2).await;
    let (_, answer2) = create(
        &app,
        &token,
        json!({
            "title": "回答2",
            "body": "正文",
            "kind": "answer",
            "coverColor": "#FDE68A",
            "questionId": qid2
        }),
    )
    .await;
    let aid2 = answer2["id"].as_str().unwrap().to_owned();
    publish(&app, &token, &aid2).await;
    let (status, _) = send(
        &app,
        "POST",
        &format!("/api/v1/works/{qid2}/unpublish"),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send(&app, "GET", &format!("/api/v1/works/{aid2}"), None, None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = send(
        &app,
        "GET",
        &format!("/api/v1/works/{qid2}/answers"),
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

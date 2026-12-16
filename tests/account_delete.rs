//! 用户注销集成测试（契约 v4.2）：匿名化、会话失效、作品隐藏、手机号可重注册。

mod common;

use axum::http::StatusCode;
use common::{send, setup};
use serde_json::json;
use serial_test::serial;

#[tokio::test]
#[serial]
async fn delete_requires_login() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (status, body) = send(&app, "DELETE", "/api/v1/me", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "unauthorized");
}

#[tokio::test]
#[serial]
async fn delete_anonymizes_user_and_hides_works() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    // u4：v2 的作者，有 4 枚徽章
    let (_, token) = common::login(&app, "13800000004").await;

    let (status, _) = send(&app, "DELETE", "/api/v1/me", Some(&token), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // 该会话立刻失效
    let (status, _) = send(&app, "GET", "/api/v1/me", Some(&token), None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (_, session) = send(&app, "GET", "/api/v1/session", Some(&token), None).await;
    assert_eq!(session["signedIn"], false);

    // 用户不可见
    let (status, _) = send(&app, "GET", "/api/v1/users/u4", None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, members) = send(&app, "GET", "/api/v1/community/members", None, None).await;
    assert!(!members.to_string().contains("\"u4\""));

    // 作品被隐藏
    let (status, _) = send(&app, "GET", "/api/v1/works/v2", None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, community) = send(&app, "GET", "/api/v1/community/works", None, None).await;
    assert!(!community.to_string().contains("\"v2\""));
    let (_, recommended) = send(
        &app,
        "GET",
        "/api/v1/community/works/recommended",
        None,
        None,
    )
    .await;
    assert!(!recommended.to_string().contains("\"v2\""));

    // 徽章派发记录与证据作品标题保留
    let (status, badge) = send(&app, "GET", "/api/v1/badges/grant-6", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(badge["article"]["title"], "街角的手风琴");

    // 手机号解绑：登录返回 404，可重新注册为新账号
    let (status, body) = send(
        &app,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({ "phone": "13800000004", "password": common::PASSWORD })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["code"], "account_not_found");

    let (status, new_session) = send(
        &app,
        "POST",
        "/api/v1/auth/register",
        None,
        Some(
            json!({ "phone": "13800000004", "nickname": "用户0004", "password": common::PASSWORD }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{new_session}");
    assert_ne!(new_session["user"]["id"], "u4");
    assert_eq!(new_session["user"]["role"], "member");
    assert_eq!(new_session["user"]["nickname"], "用户0004");
    let new_token = new_session["token"].as_str().unwrap();
    let (_, works) = send(
        &app,
        "GET",
        "/api/v1/me/works?status=all",
        Some(new_token),
        None,
    )
    .await;
    assert_eq!(works.as_array().unwrap().len(), 0);
}

#[tokio::test]
#[serial]
async fn deleted_user_comments_stay_anonymized() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    // u2 在 a1 有两条评论（c1 一级、c4 回复）且有作品 a2
    let (_, token) = common::login(&app, "13800000002").await;
    let (status, _) = send(&app, "DELETE", "/api/v1/me", Some(&token), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, threads) = send(&app, "GET", "/api/v1/works/a1/comments", None, None).await;
    assert_eq!(status, StatusCode::OK);
    let threads = threads.as_array().unwrap();
    let c1 = threads
        .iter()
        .find(|thread| thread["comment"]["id"] == "c1")
        .unwrap();
    let nickname = c1["comment"]["author"]["nickname"].as_str().unwrap();
    assert!(
        nickname.starts_with("已注销用户"),
        "作者应匿名化: {nickname}"
    );
    assert_eq!(c1["comment"]["author"]["initial"], "注");
    assert_eq!(c1["comment"]["author"]["role"], "member");

    // c4 的「回复 @昵称」保留当时快照
    let c4 = c1["replies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|reply| reply["id"] == "c4")
        .unwrap();
    assert_eq!(c4["replyToNickname"], "林间");

    // 作品 a2 也被隐藏
    let (status, _) = send(&app, "GET", "/api/v1/works/a2", None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
#[serial]
async fn delete_is_one_shot_for_the_same_token() {
    let Some((_pool, app)) = setup(true).await else {
        common::skip_notice();
        return;
    };

    let (_, token) = common::login(&app, "13800000003").await;
    let (status, _) = send(&app, "DELETE", "/api/v1/me", Some(&token), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, body) = send(&app, "DELETE", "/api/v1/me", Some(&token), None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["code"], "unauthorized");
}

//! feel-api：M1 骨架（配置 / 迁移 / 健康检查 / 会话与登录登出）。
//!
//! 设计依据：`docs/design/system-design.md`，接口契约：`docs/feel-contracts/openapi.yaml`。

pub mod activity;
pub mod api;
pub mod auth;
pub mod badges;
pub mod comments;
pub mod communities;
pub mod config;
pub mod db;
#[cfg(any(debug_assertions, feature = "dev-api"))]
pub mod dev;
pub mod error;
pub mod jobs;
pub mod media;
pub mod reactions;
pub mod reports;
pub mod seed;
pub mod users;
pub mod works;

use std::error::Error;
use std::io;

use feel::api::{AppState, router};
use feel::config::Config;
use feel::{db, seed};
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,feel=debug")),
        )
        .init();

    match std::env::args().nth(1).as_deref() {
        None => serve().await,
        Some("seed") => seed_database().await,
        Some("help" | "-h" | "--help") => {
            println!(
                "用法: feel [子命令]\n\n  (无)   启动 HTTP 服务\n  seed   清空并写入演示数据（开发用）"
            );
            Ok(())
        }
        Some(other) => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("未知子命令 {other}（可用: seed）"),
        )
        .into()),
    }
}

async fn serve() -> Result<(), Box<dyn Error>> {
    let config = Config::from_env()?;
    let pool = db::connect(&config.database_url).await?;
    db::migrate(&pool).await?;

    if config.enable_scheduler {
        let (hour, minute) = config.badge_dispatch_at;
        feel::jobs::scheduler::spawn(pool.clone(), hour, minute);
        tracing::info!(hour, minute, "T+1 徽章派发调度已启动（UTC）");
    }

    let listener = TcpListener::bind(config.bind_addr).await?;
    tracing::info!(addr = %config.bind_addr, "feel-api listening");

    axum::serve(
        listener,
        router(AppState::new(config, pool))
            .into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await?;
    Ok(())
}

/// `feel seed`：开发/演示用，先清空业务数据再写入固定种子。
async fn seed_database() -> Result<(), Box<dyn Error>> {
    let config = Config::from_env()?;
    let pool = db::connect(&config.database_url).await?;
    db::migrate(&pool).await?;
    seed::reset(&pool).await?;
    seed::demo_dataset(&pool).await?;
    tracing::info!(
        "演示数据已写入（2 个社区、4 位用户、7 篇已发布作品、1 篇草稿、4 条评论、4 条徽章规则、9 次派发）"
    );
    Ok(())
}

async fn shutdown_signal() {
    if let Err(error) = tokio::signal::ctrl_c().await {
        tracing::error!(%error, "failed to listen for shutdown signal");
    }
    tracing::info!("shutting down");
}

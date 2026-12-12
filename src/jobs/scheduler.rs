//! 进程内调度：每天 `BADGE_DISPATCH_AT`（UTC）触发一次派发。
//!
//! 单实例部署假设（设计文档 §2.2）；多副本时只应有一个副本开启 `ENABLE_SCHEDULER`，
//! 或改用 `pg_advisory_lock`。

use std::time::Duration as StdDuration;

use sqlx::PgPool;
use time::{Date, Duration, OffsetDateTime, PrimitiveDateTime, Time, UtcOffset};

use crate::jobs::badge_dispatch;

/// 距离下一次 `hour:minute`（UTC）的等待时长。
pub fn next_run_delay(now: OffsetDateTime, hour: u8, minute: u8) -> StdDuration {
    let now = now.to_offset(UtcOffset::UTC);
    let mut next = at(now.date(), hour, minute);
    if next <= now {
        next = at(now.date() + Duration::days(1), hour, minute);
    }
    (next - now)
        .try_into()
        .unwrap_or(Duration::minutes(1).try_into().unwrap())
}

fn at(date: Date, hour: u8, minute: u8) -> OffsetDateTime {
    let time = Time::from_hms(hour, minute, 0).expect("调度时间已在配置解析时校验");
    PrimitiveDateTime::new(date, time).assume_utc()
}

pub fn spawn(pool: PgPool, hour: u8, minute: u8) {
    tokio::spawn(async move {
        loop {
            let delay = next_run_delay(OffsetDateTime::now_utc(), hour, minute);
            tokio::time::sleep(delay).await;
            match badge_dispatch::dispatch(&pool).await {
                Ok(report) => tracing::info!(granted = report.granted, "T+1 徽章派发完成"),
                Err(error) => tracing::error!(%error, "T+1 徽章派发失败"),
            }
            match crate::jobs::reconcile_stats::run(&pool).await {
                Ok(report) => tracing::info!(
                    checked = report.checked,
                    drifted = report.drifted,
                    "计数核对完成"
                ),
                Err(error) => tracing::error!(%error, "计数核对失败"),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::datetime;

    #[test]
    fn waits_until_today_before_dispatch_time() {
        let now = datetime!(2026-12-12 01:00:00 UTC);
        let delay = next_run_delay(now, 3, 0);
        assert_eq!(delay, StdDuration::from_secs(2 * 60 * 60));
    }

    #[test]
    fn rolls_over_to_next_day_after_dispatch_time() {
        let now = datetime!(2026-12-12 03:00:00 UTC);
        let delay = next_run_delay(now, 3, 0);
        assert_eq!(delay, StdDuration::from_secs(24 * 60 * 60));

        let now = datetime!(2026-12-12 23:30:00 UTC);
        let delay = next_run_delay(now, 3, 0);
        assert_eq!(delay, StdDuration::from_secs(3 * 60 * 60 + 30 * 60));
    }

    #[test]
    fn handles_minutes_precision() {
        let now = datetime!(2026-12-12 02:59:30 UTC);
        let delay = next_run_delay(now, 3, 0);
        assert_eq!(delay, StdDuration::from_secs(30));
    }
}

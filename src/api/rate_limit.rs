//! 内存固定窗口限流（单实例；多副本需要换成 Redis 或网关层限流）。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug)]
pub struct RateLimiter {
    limit: u32,
    buckets: Mutex<HashMap<String, Bucket>>,
}

#[derive(Debug, Clone, Copy)]
struct Bucket {
    minute: u64,
    count: u32,
}

impl RateLimiter {
    pub fn new(limit: u32) -> Arc<Self> {
        Arc::new(Self {
            limit,
            buckets: Mutex::new(HashMap::new()),
        })
    }

    pub fn enabled(&self) -> bool {
        self.limit > 0
    }

    /// 请求是否放行；超限返回 `false`。
    pub fn check(&self, key: &str) -> bool {
        self.check_at(key, current_minute())
    }

    fn check_at(&self, key: &str, minute: u64) -> bool {
        if !self.enabled() {
            return true;
        }
        let mut buckets = self
            .buckets
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        // 只保留当前与上一分钟，避免长时间运行后无限增长
        buckets.retain(|_, bucket| bucket.minute + 1 >= minute);

        let bucket = buckets
            .entry(key.to_owned())
            .or_insert(Bucket { minute, count: 0 });
        if bucket.minute != minute {
            bucket.minute = minute;
            bucket.count = 0;
        }
        bucket.count += 1;
        bucket.count <= self.limit
    }
}

fn current_minute() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() / 60)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_up_to_limit_then_rejects() {
        let limiter = RateLimiter::new(2);
        assert!(limiter.check_at("a", 100));
        assert!(limiter.check_at("a", 100));
        assert!(!limiter.check_at("a", 100));
        // 另一个 key 独立计数
        assert!(limiter.check_at("b", 100));
    }

    #[test]
    fn resets_on_next_minute() {
        let limiter = RateLimiter::new(1);
        assert!(limiter.check_at("a", 100));
        assert!(!limiter.check_at("a", 100));
        assert!(limiter.check_at("a", 101));
    }

    #[test]
    fn disabled_when_limit_is_zero() {
        let limiter = RateLimiter::new(0);
        for _ in 0..10 {
            assert!(limiter.check_at("a", 100));
        }
    }
}

//! 运行配置：全部来自环境变量，见 system-design.md §8。

use std::net::SocketAddr;

#[derive(Debug, Clone)]
pub struct Config {
    pub database_url: String,
    pub bind_addr: SocketAddr,
    /// 是否挂载 `/dev/*` 演示接口（M6 才真正使用，这里先占位）。
    pub enable_dev_api: bool,
    /// 重置密码的 mock 短信验证码（开发/演示用；生产需替换为真实短信服务）。
    pub sms_mock_code: String,
    /// 会话 token 有效期（天）。
    pub token_ttl_days: i64,
    /// 是否启用进程内定时任务（T+1 徽章派发）。
    pub enable_scheduler: bool,
    /// T+1 派发时刻（UTC，时, 分）。
    pub badge_dispatch_at: (u8, u8),
    /// 每分钟每 token/IP 的请求上限；0 表示关闭限流。
    pub rate_limit_per_minute: u32,
    /// UV 日界时区偏移（分钟），例如 +08:00 = 480；默认 0（UTC）。
    pub uv_day_offset_minutes: i32,
    /// 登录时提升为 operator 的手机号（运营账号引导）。
    pub operator_phones: Vec<String>,
    /// 每用户最多拥有的社区数（创建上限，v5.1）。
    pub max_communities_per_user: u32,
    /// 媒体文件存放目录（封面 / 正文配图）。
    pub media_dir: std::path::PathBuf,
    /// 单张图片大小上限（字节）。
    pub media_max_bytes: u64,
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("缺少环境变量 {0}")]
    Missing(&'static str),
    #[error("环境变量 {name} 取值非法: {value}")]
    Invalid { name: &'static str, value: String },
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_getter(|key| std::env::var(key).ok())
    }

    /// 便于测试：从任意键值来源构造配置。
    pub fn from_getter(get: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let database_url = get("DATABASE_URL").ok_or(ConfigError::Missing("DATABASE_URL"))?;

        let bind_addr = match get("BIND_ADDR") {
            Some(value) => value.parse().map_err(|_| ConfigError::Invalid {
                name: "BIND_ADDR",
                value,
            })?,
            None => SocketAddr::from(([0, 0, 0, 0], 8080)),
        };

        let enable_dev_api = match get("ENABLE_DEV_API") {
            Some(value) => match value.to_ascii_lowercase().as_str() {
                "1" | "true" | "yes" => true,
                "0" | "false" | "no" | "" => false,
                _ => {
                    return Err(ConfigError::Invalid {
                        name: "ENABLE_DEV_API",
                        value,
                    });
                }
            },
            None => false,
        };

        let sms_mock_code = get("SMS_MOCK_CODE").unwrap_or_else(|| "123456".to_owned());
        let token_ttl_days = match get("TOKEN_TTL_DAYS") {
            Some(value) => value.parse().map_err(|_| ConfigError::Invalid {
                name: "TOKEN_TTL_DAYS",
                value,
            })?,
            None => 30,
        };

        let enable_scheduler = match get("ENABLE_SCHEDULER") {
            Some(value) => match value.to_ascii_lowercase().as_str() {
                "1" | "true" | "yes" => true,
                "0" | "false" | "no" | "" => false,
                _ => {
                    return Err(ConfigError::Invalid {
                        name: "ENABLE_SCHEDULER",
                        value,
                    });
                }
            },
            None => true,
        };

        let badge_dispatch_at = match get("BADGE_DISPATCH_AT") {
            Some(value) => parse_hh_mm(&value).ok_or(ConfigError::Invalid {
                name: "BADGE_DISPATCH_AT",
                value,
            })?,
            None => (3, 0),
        };

        let rate_limit_per_minute = match get("RATE_LIMIT_PER_MINUTE") {
            Some(value) => value.parse().map_err(|_| ConfigError::Invalid {
                name: "RATE_LIMIT_PER_MINUTE",
                value,
            })?,
            None => 120,
        };

        let media_dir = match get("MEDIA_DIR") {
            Some(value) if !value.trim().is_empty() => std::path::PathBuf::from(value.trim()),
            _ => std::path::PathBuf::from("./data/media"),
        };
        let media_max_bytes = match get("MEDIA_MAX_BYTES") {
            Some(value) => value.parse().map_err(|_| ConfigError::Invalid {
                name: "MEDIA_MAX_BYTES",
                value,
            })?,
            None => 5 * 1024 * 1024,
        };

        let max_communities_per_user = match get("MAX_COMMUNITIES_PER_USER") {
            Some(value) => value.parse().map_err(|_| ConfigError::Invalid {
                name: "MAX_COMMUNITIES_PER_USER",
                value,
            })?,
            None => 3,
        };
        let operator_phones = get("OPERATOR_PHONES")
            .map(|value| {
                value
                    .split(',')
                    .map(str::trim)
                    .filter(|phone| !phone.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();

        let uv_day_offset_minutes = match get("UV_DAY_TZ") {
            Some(value) => parse_utc_offset(&value).ok_or(ConfigError::Invalid {
                name: "UV_DAY_TZ",
                value,
            })?,
            None => 0,
        };

        Ok(Self {
            database_url,
            bind_addr,
            enable_dev_api,
            sms_mock_code,
            token_ttl_days,
            enable_scheduler,
            badge_dispatch_at,
            rate_limit_per_minute,
            uv_day_offset_minutes,
            operator_phones,
            max_communities_per_user,
            media_dir,
            media_max_bytes,
        })
    }
}

/// 解析 `HH:MM`（UTC），范围非法返回 `None`。
fn parse_hh_mm(value: &str) -> Option<(u8, u8)> {
    let (hour, minute) = value.trim().split_once(':')?;
    let hour: u8 = hour.parse().ok()?;
    let minute: u8 = minute.parse().ok()?;
    (hour < 24 && minute < 60).then_some((hour, minute))
}

/// 解析 UV 日界时区：`UTC` 或 `+08:00` / `-05:00`（范围 -12:00..=+14:00）。
fn parse_utc_offset(value: &str) -> Option<i32> {
    let value = value.trim();
    if value.eq_ignore_ascii_case("utc") {
        return Some(0);
    }
    let (sign, rest) = match value.as_bytes().first()? {
        b'+' => (1, &value[1..]),
        b'-' => (-1, &value[1..]),
        _ => return None,
    };
    let (hour, minute) = rest.split_once(':')?;
    let hour: i32 = hour.parse().ok()?;
    let minute: i32 = minute.parse().ok()?;
    if !(0..=14).contains(&hour) || !(0..60).contains(&minute) || (hour == 14 && minute != 0) {
        return None;
    }
    Some(sign * (hour * 60 + minute))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn cfg(pairs: &[(&str, &str)]) -> Result<Config, ConfigError> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        Config::from_getter(|key| map.get(key).cloned())
    }

    #[test]
    fn requires_database_url() {
        assert!(matches!(
            cfg(&[]),
            Err(ConfigError::Missing("DATABASE_URL"))
        ));
    }

    #[test]
    fn defaults_are_dev_friendly() {
        let config = cfg(&[("DATABASE_URL", "postgres://localhost/feel")]).unwrap();
        assert_eq!(config.bind_addr.to_string(), "0.0.0.0:8080");
        assert!(!config.enable_dev_api);
        assert_eq!(config.sms_mock_code, "123456");
        assert_eq!(config.token_ttl_days, 30);
        assert!(config.enable_scheduler);
        assert_eq!(config.badge_dispatch_at, (3, 0));
        assert_eq!(config.rate_limit_per_minute, 120);
        assert_eq!(config.uv_day_offset_minutes, 0);
    }

    #[test]
    fn parses_uv_day_timezone() {
        let config = cfg(&[("DATABASE_URL", "x"), ("UV_DAY_TZ", "+08:00")]).unwrap();
        assert_eq!(config.uv_day_offset_minutes, 480);
        let config = cfg(&[("DATABASE_URL", "x"), ("UV_DAY_TZ", "-05:30")]).unwrap();
        assert_eq!(config.uv_day_offset_minutes, -330);
        let config = cfg(&[("DATABASE_URL", "x"), ("UV_DAY_TZ", "UTC")]).unwrap();
        assert_eq!(config.uv_day_offset_minutes, 0);
        for bad in ["+15:00", "+08:60", "0800", "Asia/Shanghai"] {
            assert!(
                matches!(
                    cfg(&[("DATABASE_URL", "x"), ("UV_DAY_TZ", bad)]),
                    Err(ConfigError::Invalid {
                        name: "UV_DAY_TZ",
                        ..
                    })
                ),
                "{bad} 应被拒绝"
            );
        }
    }

    #[test]
    fn parses_rate_limit() {
        let config = cfg(&[("DATABASE_URL", "x"), ("RATE_LIMIT_PER_MINUTE", "0")]).unwrap();
        assert_eq!(config.rate_limit_per_minute, 0);

        assert!(matches!(
            cfg(&[("DATABASE_URL", "x"), ("RATE_LIMIT_PER_MINUTE", "many")]),
            Err(ConfigError::Invalid {
                name: "RATE_LIMIT_PER_MINUTE",
                ..
            })
        ));
    }

    #[test]
    fn parses_dispatch_time() {
        let config = cfg(&[("DATABASE_URL", "x"), ("BADGE_DISPATCH_AT", "23:45")]).unwrap();
        assert_eq!(config.badge_dispatch_at, (23, 45));

        let config = cfg(&[("DATABASE_URL", "x"), ("ENABLE_SCHEDULER", "false")]).unwrap();
        assert!(!config.enable_scheduler);
    }

    #[test]
    fn rejects_invalid_values() {
        assert!(matches!(
            cfg(&[("DATABASE_URL", "x"), ("BIND_ADDR", "nope")]),
            Err(ConfigError::Invalid {
                name: "BIND_ADDR",
                ..
            })
        ));
        assert!(matches!(
            cfg(&[("DATABASE_URL", "x"), ("ENABLE_DEV_API", "maybe")]),
            Err(ConfigError::Invalid {
                name: "ENABLE_DEV_API",
                ..
            })
        ));
        assert!(matches!(
            cfg(&[("DATABASE_URL", "x"), ("TOKEN_TTL_DAYS", "30d")]),
            Err(ConfigError::Invalid {
                name: "TOKEN_TTL_DAYS",
                ..
            })
        ));
        for bad in ["03:99", "24:00", "abc", "03"] {
            assert!(
                matches!(
                    cfg(&[("DATABASE_URL", "x"), ("BADGE_DISPATCH_AT", bad)]),
                    Err(ConfigError::Invalid {
                        name: "BADGE_DISPATCH_AT",
                        ..
                    })
                ),
                "{bad} 应被拒绝"
            );
        }
        assert!(matches!(
            cfg(&[("DATABASE_URL", "x"), ("ENABLE_SCHEDULER", "maybe")]),
            Err(ConfigError::Invalid {
                name: "ENABLE_SCHEDULER",
                ..
            })
        ));
    }
}

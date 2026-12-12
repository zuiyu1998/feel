//! 运行配置：全部来自环境变量，见 system-design.md §8。

use std::net::SocketAddr;

#[derive(Debug, Clone)]
pub struct Config {
    pub database_url: String,
    pub bind_addr: SocketAddr,
    /// 是否挂载 `/dev/*` 演示接口（M6 才真正使用，这里先占位）。
    pub enable_dev_api: bool,
    /// v1 使用固定验证码，v1.1 接真实短信。
    pub sms_mock_code: String,
    /// 会话 token 有效期（天）。
    pub token_ttl_days: i64,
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

        Ok(Self {
            database_url,
            bind_addr,
            enable_dev_api,
            sms_mock_code,
            token_ttl_days,
        })
    }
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
    }
}

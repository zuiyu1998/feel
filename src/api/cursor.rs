//! keyset 分页参数：`?limit=&cursor=`（契约 v1.3）。
//!
//! - `cursor` 是上一页最后一条数据的 id（作品 id / 评论 id / 动态事件 id）；无法解析或不存在的游标
//!   视为「没有更多数据」，返回空数组而不是报错（契约允许任意字符串）。
//! - 查询串自己解析：非法 UTF-8 的 cursor 按未传处理，避免返回 400。

use axum::extract::FromRequestParts;
use axum::http::request::Parts;

use crate::error::ApiError;

/// URL 查询参数 `?limit=&cursor=`。
#[derive(Debug, Default)]
pub struct PageQuery {
    pub limit: Option<i64>,
    pub cursor: Option<String>,
}

impl PageQuery {
    /// 解析并校验 `limit`（1–50）。`default_limit = None` 表示不传时不分页。
    pub fn limit(&self, default_limit: Option<i64>) -> Result<Option<i64>, ApiError> {
        match self.limit {
            Some(value) if (1..=50).contains(&value) => Ok(Some(value)),
            Some(_) => Err(ApiError::Invalid("limit 需在 1–50 之间")),
            None if self.cursor.is_some() => Ok(Some(default_limit.unwrap_or(50))),
            None => Ok(default_limit),
        }
    }

    pub fn cursor_id(&self) -> Option<&str> {
        self.cursor.as_deref().filter(|id| !id.is_empty())
    }
}

impl<S: Send + Sync> FromRequestParts<S> for PageQuery {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        page_from_pairs(&parse_query(parts.uri.query()))
    }
}

/// 从已解析的查询串构造分页参数（`MyWorksQuery` 复用）。
pub fn page_from_pairs(pairs: &[(String, Option<String>)]) -> Result<PageQuery, ApiError> {
    let limit = match query_value(pairs, "limit") {
        Some(value) => {
            let value = value.ok_or(ApiError::Invalid("limit 不合法"))?;
            Some(
                value
                    .parse()
                    .map_err(|_| ApiError::Invalid("limit 不合法"))?,
            )
        }
        None => None,
    };
    let cursor = match query_value(pairs, "cursor") {
        Some(Some(value)) if !value.is_empty() => {
            if value.chars().count() > 256 {
                return Err(ApiError::Invalid("cursor 过长"));
            }
            // 控制字符（含 NUL）不能发给 PostgreSQL；契约只限制长度，按「没有更多数据」处理
            if value.chars().any(char::is_control) {
                None
            } else {
                Some(value)
            }
        }
        _ => None,
    };
    Ok(PageQuery { limit, cursor })
}

/// 宽松解析查询串：`(key, Option<value>)`，value 为 `None` 表示百分号解码失败。
pub fn parse_query(query: Option<&str>) -> Vec<(String, Option<String>)> {
    let Some(query) = query else {
        return Vec::new();
    };
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| match pair.split_once('=') {
            Some((key, value)) => (
                percent_decode(key).unwrap_or_default(),
                percent_decode(value),
            ),
            None => (
                percent_decode(pair).unwrap_or_default(),
                Some(String::new()),
            ),
        })
        .collect()
}

/// 取某个键；`None` = 键不存在，`Some(None)` = 值无法解码。
pub fn query_value(pairs: &[(String, Option<String>)], key: &str) -> Option<Option<String>> {
    pairs
        .iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.clone())
}

fn percent_decode(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_query_pairs() {
        let pairs = parse_query(Some("limit=20&cursor=a1"));
        assert_eq!(query_value(&pairs, "limit"), Some(Some("20".into())));
        assert_eq!(query_value(&pairs, "cursor"), Some(Some("a1".into())));
        assert_eq!(query_value(&pairs, "missing"), None);
    }

    #[test]
    fn invalid_utf8_value_is_marked() {
        let pairs = parse_query(Some("cursor=%FF%FE"));
        assert_eq!(query_value(&pairs, "cursor"), Some(None));
    }

    #[test]
    fn resolves_limit() {
        let query = PageQuery {
            limit: Some(20),
            cursor: None,
        };
        assert_eq!(query.limit(None).unwrap(), Some(20));

        for bad in [0, 51] {
            let query = PageQuery {
                limit: Some(bad),
                cursor: None,
            };
            assert!(query.limit(None).is_err(), "limit {bad} 应被拒绝");
        }

        let query = PageQuery {
            limit: None,
            cursor: Some("a1".into()),
        };
        assert_eq!(query.limit(None).unwrap(), Some(50), "带游标时使用默认上限");
        assert_eq!(query.cursor_id(), Some("a1"));
    }

    #[test]
    fn empty_cursor_is_absent() {
        let query = PageQuery {
            limit: None,
            cursor: Some(String::new()),
        };
        assert_eq!(query.cursor_id(), None);
    }

    #[test]
    fn control_char_cursor_is_treated_as_absent() {
        let pairs = parse_query(Some("cursor=%00&limit=5"));
        let query = page_from_pairs(&pairs).unwrap();
        assert_eq!(query.cursor_id(), None, "NUL 游标不能进数据库");
        assert_eq!(query.limit, Some(5));
    }
}

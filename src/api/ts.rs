//! 时间序列化：契约要求 ISO-8601 UTC 且示例为毫秒精度（`2026-12-12T08:00:00.000Z`）。
//!
//! `time` 默认的 serde 表示是元组，会输出 `[2026,346,...]`，因此这里统一转换。

use serde::Serializer;
use time::OffsetDateTime;
use time::UtcOffset;
use time::format_description::FormatItem;
use time::macros::format_description;

const FORMAT: &[FormatItem<'static>] =
    format_description!("[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:3]Z");

pub fn format_timestamp(value: &OffsetDateTime) -> Result<String, time::error::Format> {
    value.to_offset(UtcOffset::UTC).format(FORMAT)
}

pub fn serialize<S: Serializer>(value: &OffsetDateTime, serializer: S) -> Result<S::Ok, S::Error> {
    let text = format_timestamp(value).map_err(serde::ser::Error::custom)?;
    serializer.serialize_str(&text)
}

/// 供 `Option<OffsetDateTime>` 字段使用：`None` 序列化为 `null`。
pub mod option {
    use super::*;

    pub fn serialize<S: Serializer>(
        value: &Option<OffsetDateTime>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match value {
            Some(value) => super::serialize(value, serializer),
            None => serializer.serialize_none(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::Duration;
    use time::macros::datetime;

    #[test]
    fn formats_as_utc_milliseconds() {
        let beijing = datetime!(2026-12-12 16:00:00.123456789 +08:00);
        assert_eq!(
            format_timestamp(&beijing).unwrap(),
            "2026-12-12T08:00:00.123Z"
        );
    }

    #[test]
    fn truncates_sub_millisecond_digits() {
        let value = datetime!(2026-01-02 03:04:05.999999999 UTC);
        assert_eq!(
            format_timestamp(&value).unwrap(),
            "2026-01-02T03:04:05.999Z"
        );
    }

    #[test]
    fn handles_whole_seconds() {
        assert_eq!(
            format_timestamp(&datetime!(2026-12-12 08:00:00 UTC)).unwrap(),
            "2026-12-12T08:00:00.000Z"
        );
        assert_eq!(
            format_timestamp(&(datetime!(2026-12-12 08:00:00 UTC) + Duration::seconds(1))).unwrap(),
            "2026-12-12T08:00:01.000Z"
        );
    }
}

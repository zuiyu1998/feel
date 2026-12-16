//! 密码哈希与校验：Argon2id（PHC 字符串存储），规则见契约 v4.8。
//!
//! 调试构建（dev/test）使用低成本参数加快测试与本地开发；release 使用 Argon2 默认参数
//! （Argon2id，19 MiB / 2 轮）；校验时参数取自存储的 PHC 字符串本身。

use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm, Argon2, Params, Version};

use crate::error::ApiError;

pub const PASSWORD_MIN_CHARS: usize = 8;
pub const PASSWORD_MAX_CHARS: usize = 64;

fn hasher() -> Argon2<'static> {
    if cfg!(debug_assertions) {
        let params = Params::new(1024, 1, 1, None).expect("演示参数合法");
        Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
    } else {
        Argon2::default()
    }
}

/// 密码规则：8–64 个字符（按 Unicode 标量计数）。
pub fn validate_password(plain: &str) -> Result<(), ApiError> {
    let length = plain.chars().count();
    if !(PASSWORD_MIN_CHARS..=PASSWORD_MAX_CHARS).contains(&length) {
        return Err(ApiError::InvalidPassword);
    }
    Ok(())
}

/// 生成密码哈希（PHC 字符串，含随机盐）。
pub fn hash_password(plain: &str) -> Result<String, ApiError> {
    validate_password(plain)?;
    let salt = SaltString::generate(&mut OsRng);
    hasher()
        .hash_password(plain.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(|error| {
            tracing::error!(%error, "密码哈希失败");
            ApiError::Internal
        })
}

/// 校验密码；哈希格式异常或密码不匹配都返回 `false`。
pub fn verify_password(plain: &str, hash: &str) -> bool {
    match PasswordHash::new(hash) {
        Ok(parsed) => hasher().verify_password(plain.as_bytes(), &parsed).is_ok(),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_password_bounds() {
        assert!(validate_password("12345678").is_ok());
        assert!(validate_password(&"a".repeat(64)).is_ok());
        assert!(matches!(
            validate_password("1234567"),
            Err(ApiError::InvalidPassword)
        ));
        assert!(matches!(
            validate_password(&"a".repeat(65)),
            Err(ApiError::InvalidPassword)
        ));
    }

    #[test]
    fn hash_and_verify_roundtrip() {
        let hash = hash_password("s3cret-pass").expect("哈希成功");
        assert!(hash.starts_with("$argon2id$"), "PHC 字符串: {hash}");
        assert_ne!(hash, "s3cret-pass");
        assert!(verify_password("s3cret-pass", &hash));
        assert!(!verify_password("wrong-pass", &hash));
        assert!(!verify_password("s3cret-pass", "not-a-phc-string"));
    }

    #[test]
    fn salts_are_random() {
        let first = hash_password("s3cret-pass").unwrap();
        let second = hash_password("s3cret-pass").unwrap();
        assert_ne!(first, second, "相同密码每次哈希应不同");
    }
}

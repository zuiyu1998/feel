//! 反馈与连接：三档反馈（feel / want / pass）与双向连接判定。
//!
//! 规则见契约 `business-rules.md §6` 与设计文档 §5.5。

use sqlx::PgPool;
use sqlx::postgres::PgConnection;

use crate::api::dto::{Badge, PersonDetail};
use crate::badges;
use crate::error::ApiError;
use crate::users;
use crate::works;

#[derive(Debug, Clone, Copy, PartialEq, Eq, sqlx::Type)]
#[sqlx(type_name = "reaction_kind", rename_all = "lowercase")]
pub enum ReactionKind {
    Feel,
    Want,
    Pass,
}

impl ReactionKind {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "feel" => Some(Self::Feel),
            "want" => Some(Self::Want),
            "pass" => Some(Self::Pass),
            _ => None,
        }
    }

    /// `pass` 不参与连接。
    fn connects(self) -> bool {
        matches!(self, Self::Feel | Self::Want)
    }
}

pub mod handler;

/// 第一印象：用户资料 + 前 20 徽章 + 连接/反馈状态。
pub async fn person_detail(
    pool: &PgPool,
    target_id: &str,
    viewer: Option<&str>,
) -> Result<Option<PersonDetail>, sqlx::Error> {
    let Some(user) = users::find_by_id(pool, target_id).await? else {
        return Ok(None);
    };

    let badge_rows = badges::for_user(pool, target_id, badges::MAX_BADGES).await?;
    let total_badges = badges::count_for_user(pool, target_id).await?;
    let community_name = works::community_name(pool, &user.community_id)
        .await?
        .unwrap_or_default();

    let (connected, already_reacted) = match viewer {
        Some(viewer) if viewer != target_id => (
            is_connected(pool, viewer, target_id).await?,
            has_reacted(pool, viewer, target_id).await?,
        ),
        _ => (false, false),
    };

    Ok(Some(PersonDetail {
        user: user.into_dto(),
        badges: badge_rows.into_iter().map(Badge::from).collect(),
        total_badges,
        connected,
        already_reacted,
        community_name,
    }))
}

/// 提交三档反馈；双向 `feel | want` 成立即建立连接，返回当前连接状态。
pub async fn react(
    pool: &PgPool,
    actor_id: &str,
    target_id: &str,
    kind: ReactionKind,
) -> Result<bool, ApiError> {
    if actor_id == target_id {
        return Err(ApiError::Invalid("不能对自己提交反馈"));
    }
    if users::find_by_id(pool, target_id).await?.is_none() {
        return Err(ApiError::NotFound);
    }

    let mut tx = pool.begin().await?;

    sqlx::query(
        "INSERT INTO reactions (user_id, target_id, kind, updated_at) \
         VALUES ($1, $2, $3, now()) \
         ON CONFLICT (user_id, target_id) \
         DO UPDATE SET kind = excluded.kind, updated_at = now()",
    )
    .bind(actor_id)
    .bind(target_id)
    .bind(kind)
    .execute(&mut *tx)
    .await?;

    if kind.connects() {
        let reverse: Option<ReactionKind> =
            sqlx::query_scalar("SELECT kind FROM reactions WHERE user_id = $1 AND target_id = $2")
                .bind(target_id)
                .bind(actor_id)
                .fetch_optional(&mut *tx)
                .await?;

        if reverse.is_some_and(ReactionKind::connects) {
            let (user_a, user_b) = if actor_id < target_id {
                (actor_id, target_id)
            } else {
                (target_id, actor_id)
            };
            sqlx::query(
                "INSERT INTO connections (user_a, user_b) VALUES ($1, $2) \
                 ON CONFLICT (user_a, user_b) DO NOTHING",
            )
            .bind(user_a)
            .bind(user_b)
            .execute(&mut *tx)
            .await?;
        }
    }

    let connected = connected_with(&mut tx, actor_id, target_id).await?;
    tx.commit().await?;
    Ok(connected)
}

pub async fn is_connected(pool: &PgPool, viewer: &str, target: &str) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS ( \
             SELECT 1 FROM connections \
             WHERE (user_a = $1 AND user_b = $2) OR (user_a = $2 AND user_b = $1) \
         )",
    )
    .bind(viewer)
    .bind(target)
    .fetch_one(pool)
    .await
}

async fn connected_with(
    conn: &mut PgConnection,
    viewer: &str,
    target: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS ( \
             SELECT 1 FROM connections \
             WHERE (user_a = $1 AND user_b = $2) OR (user_a = $2 AND user_b = $1) \
         )",
    )
    .bind(viewer)
    .bind(target)
    .fetch_one(conn)
    .await
}

pub async fn has_reacted(pool: &PgPool, viewer: &str, target: &str) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM reactions WHERE user_id = $1 AND target_id = $2)",
    )
    .bind(viewer)
    .bind(target)
    .fetch_one(pool)
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_contract_kinds() {
        assert_eq!(ReactionKind::parse("feel"), Some(ReactionKind::Feel));
        assert_eq!(ReactionKind::parse("want"), Some(ReactionKind::Want));
        assert_eq!(ReactionKind::parse("pass"), Some(ReactionKind::Pass));
        assert_eq!(ReactionKind::parse("love"), None);
        assert_eq!(ReactionKind::parse(""), None);
    }

    #[test]
    fn only_feel_and_want_connect() {
        assert!(ReactionKind::Feel.connects());
        assert!(ReactionKind::Want.connects());
        assert!(!ReactionKind::Pass.connects());
    }
}

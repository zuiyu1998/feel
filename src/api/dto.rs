//! HTTP DTO：字段与 `openapi.yaml` 的 schema 一一对应（camelCase）。

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use super::ts;
use crate::communities::{CommunityRole, CommunityStatus};
use crate::users::UserRow;
use crate::works::{WorkKind, WorkStatus};

/// `#/components/schemas/User`
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct User {
    pub id: String,
    pub nickname: String,
    pub initial: String,
    pub avatar_color: String,
    pub community_id: String,
    #[serde(with = "ts")]
    pub last_active_at: OffsetDateTime,
    pub comment_count: i32,
    pub replies_received: i32,
    #[serde(with = "ts::option")]
    pub nickname_changed_at: Option<OffsetDateTime>,
    pub role: crate::users::UserRole,
}

impl From<UserRow> for User {
    fn from(row: UserRow) -> Self {
        Self {
            id: row.id,
            nickname: row.nickname,
            initial: row.initial,
            avatar_color: row.avatar_color,
            community_id: row.community_id,
            last_active_at: row.last_active_at,
            comment_count: row.comment_count,
            replies_received: row.replies_received,
            nickname_changed_at: row.nickname_changed_at,
            role: row.role,
        }
    }
}

/// `#/components/schemas/Session`
///
/// 契约里 `Session` 只声明 `signedIn` / `user`，没有 token 字段（G-14）：
/// 登录响应额外带 `token`（OpenAPI 默认允许额外字段），其他场景不序列化。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub signed_in: bool,
    pub user: Option<User>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    pub permissions: Vec<crate::users::Permission>,
}

/// `POST /auth/register` 请求体（契约 v4.4）。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisterRequest {
    pub phone: String,
    pub nickname: String,
    pub password: String,
}

/// `POST /auth/login` 请求体（契约 v4.8：手机号 + 密码）。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginRequest {
    pub phone: String,
    pub password: String,
}

/// `PATCH /me/password` 请求体（契约 v4.9）。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangePasswordRequest {
    pub current_password: String,
    pub new_password: String,
}

/// `POST /auth/password/reset` 请求体（契约 v4.9）。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResetPasswordRequest {
    pub phone: String,
    pub code: String,
    pub new_password: String,
}

/// `#/components/schemas/Media`（契约 v4.3）
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Media {
    pub id: String,
    pub url: String,
    pub mime: String,
    pub size: i64,
}

/// `#/components/schemas/Work`
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Work {
    pub id: String,
    pub author_id: String,
    pub community_id: String,
    pub title: String,
    pub body: String,
    pub status: WorkStatus,
    #[serde(with = "ts::option")]
    pub published_at: Option<OffsetDateTime>,
    #[serde(with = "ts")]
    pub updated_at: OffsetDateTime,
    pub kind: WorkKind,
    pub cover_color: String,
    pub cover_url: Option<String>,
    pub duration_seconds: Option<i32>,
    pub question_id: Option<String>,
}

/// `#/components/schemas/WorkSummary`（v2.0：列表不返回正文，直接带统计）
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkSummary {
    pub id: String,
    pub author_id: String,
    pub community_id: String,
    pub title: String,
    pub excerpt: String,
    pub status: WorkStatus,
    #[serde(with = "ts::option")]
    pub published_at: Option<OffsetDateTime>,
    #[serde(with = "ts")]
    pub updated_at: OffsetDateTime,
    pub kind: WorkKind,
    pub cover_color: String,
    pub cover_url: Option<String>,
    pub duration_seconds: Option<i32>,
    pub question_id: Option<String>,
    pub stats: ArticleStats,
}

impl From<crate::works::WorkWithStats> for WorkSummary {
    fn from(row: crate::works::WorkWithStats) -> Self {
        let work = row.work;
        Self {
            stats: ArticleStats {
                article_id: work.id.clone(),
                views: row.views,
                unique_views: row.unique_views,
                saved_by: row.saved_by,
                likes: row.likes,
            },
            excerpt: crate::works::excerpt(&work.body),
            id: work.id,
            author_id: work.author_id,
            community_id: work.community_id,
            title: work.title,
            status: work.status,
            published_at: work.published_at,
            updated_at: work.updated_at,
            kind: work.kind,
            cover_color: work.cover_color,
            cover_url: work.cover_url,
            duration_seconds: work.duration_seconds,
            question_id: work.question_id,
        }
    }
}

/// `#/components/schemas/ArticleStats`
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArticleStats {
    pub article_id: String,
    pub views: i64,
    pub unique_views: i64,
    pub saved_by: i32,
    pub likes: i32,
}

/// `#/components/schemas/WorkView`
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkView {
    pub article: Work,
    pub author: User,
    pub stats: ArticleStats,
    pub saved: bool,
    pub liked: bool,
    pub community_name: String,
}

/// `#/components/schemas/Community`（契约 v5.0）
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Community {
    pub id: String,
    pub name: String,
    pub description: String,
    pub avatar_color: String,
    pub rules: String,
    pub status: CommunityStatus,
    pub member_count: i64,
    pub work_count: i64,
    #[serde(with = "ts")]
    pub created_at: OffsetDateTime,
    pub joined: bool,
    pub my_role: Option<CommunityRole>,
    pub latest_announcement: Option<Announcement>,
}

/// `#/components/schemas/Announcement`（契约 v5.1）
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Announcement {
    pub id: String,
    pub community_id: String,
    pub author_id: String,
    pub title: String,
    pub body: String,
    pub pinned: bool,
    #[serde(with = "ts")]
    pub created_at: OffsetDateTime,
    #[serde(with = "ts")]
    pub updated_at: OffsetDateTime,
}

/// `#/components/schemas/CommunityPin`（契约 v5.1）
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommunityPin {
    pub community_id: String,
    pub work_id: String,
    pub kind: crate::communities::PinKind,
    #[serde(with = "ts")]
    pub pinned_at: OffsetDateTime,
}

/// `#/components/schemas/CommunityBadge`（契约 v5.6）
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommunityBadge {
    pub level: i64,
    pub name: String,
    #[serde(with = "ts")]
    pub awarded_at: OffsetDateTime,
}

/// `#/components/schemas/CommunityBadgeLevel`（契约 v5.6）
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommunityBadgeLevel {
    pub level: i64,
    pub name: String,
    pub custom: bool,
}

/// `#/components/schemas/MyCommunityBadge`（契约 v5.6）
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MyCommunityBadge {
    pub community_id: String,
    pub community_name: String,
    pub level: i64,
    pub name: String,
    #[serde(with = "ts")]
    pub awarded_at: OffsetDateTime,
}

/// `#/components/schemas/CommunityMemberXp`（契约 v5.7）
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommunityMemberXp {
    pub community_id: String,
    pub user_id: String,
    pub xp: i64,
    pub level: i64,
    pub next_level_xp: Option<i64>,
    #[serde(with = "ts::option")]
    pub updated_at: Option<OffsetDateTime>,
}

/// `#/components/schemas/CommunityMember`（契约 v5.0：含社区角色与加入时间；v5.6 含社区徽章）
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommunityMember {
    pub user: User,
    pub badge_count: i64,
    #[serde(with = "ts")]
    pub last_active_at: OffsetDateTime,
    pub role: CommunityRole,
    #[serde(with = "ts")]
    pub joined_at: OffsetDateTime,
    pub community_badge: Option<CommunityBadge>,
}

/// `#/components/schemas/CommunityMembership`（契约 v5.0）
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommunityMembership {
    pub community_id: String,
    pub role: CommunityRole,
    #[serde(with = "ts")]
    pub joined_at: OffsetDateTime,
}

/// `#/components/schemas/MyCommunity`（契约 v5.0）
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MyCommunity {
    pub community: Community,
    pub role: CommunityRole,
    #[serde(with = "ts")]
    pub joined_at: OffsetDateTime,
}

/// `PATCH /communities/{id}/members/{userId}/role` 请求体（契约 v5.0）
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeCommunityRoleRequest {
    pub role: String,
}

/// `POST /communities` 请求体（契约 v5.1）
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateCommunityRequest {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub avatar_color: Option<String>,
    #[serde(default)]
    pub rules: Option<String>,
}

/// `PATCH /communities/{id}` 请求体（契约 v5.1）
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCommunityRequest {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub avatar_color: Option<String>,
    #[serde(default)]
    pub rules: Option<String>,
}

/// `POST /communities/{id}/announcements` 请求体（契约 v5.1）
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateAnnouncementRequest {
    pub title: String,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub pinned: Option<bool>,
}

/// `PATCH /communities/{id}/announcements/{announcementId}` 请求体（契约 v5.1）
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateAnnouncementRequest {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub pinned: Option<bool>,
}

/// `POST /communities/{id}/pins` 请求体（契约 v5.1）
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatePinRequest {
    pub work_id: String,
    pub kind: String,
}

/// `#/components/schemas/CommunitySanction`（契约 v5.2）
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommunitySanction {
    pub community_id: String,
    pub user_id: String,
    pub banned: bool,
    #[serde(with = "ts::option")]
    pub muted_until: Option<OffsetDateTime>,
    pub reason: String,
    #[serde(with = "ts")]
    pub created_at: OffsetDateTime,
}

/// `#/components/schemas/CommunityStats`（契约 v5.2）
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommunityStats {
    pub community_id: String,
    pub member_count: i64,
    pub work_count: i64,
    pub total_views: i64,
    pub total_unique_views: i64,
    pub total_saves: i64,
    pub total_likes: i64,
    pub comment_count: i64,
    pub new_members_7d: i64,
    pub new_works_7d: i64,
}

/// `#/components/schemas/CommunityRecommendation`（契约 v5.4）
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommunityRecommendation {
    pub community: Community,
    pub score: i64,
    pub recent_members_7d: i64,
    pub recent_works_7d: i64,
}

/// `#/components/schemas/CommunityMemberRanking`（契约 v5.4）
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommunityMemberRanking {
    pub rank: i64,
    pub member: CommunityMember,
    pub score: i64,
    pub xp: i64,
    pub level: i64,
    pub work_count: i64,
    pub likes_received: i64,
    pub comment_count: i64,
}

/// `#/components/schemas/CommunityWorkRanking`（契约 v5.4）
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommunityWorkRanking {
    pub rank: i64,
    pub work: WorkSummary,
    pub score: i64,
    pub comment_count: i64,
}

/// `PUT /communities/{id}/owner` 请求体（契约 v5.2）
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferOwnerRequest {
    pub user_id: String,
}

/// `PUT /communities/{id}/badge-levels/{level}` 请求体（契约 v5.6）
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateBadgeLevelRequest {
    pub name: String,
}

/// `PUT /communities/{id}/members/{userId}/badge` 请求体（契约 v5.6）
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetMemberBadgeRequest {
    pub level: i64,
}

/// `POST /communities/{id}/members/{userId}/mute` 请求体（契约 v5.2）
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MuteMemberRequest {
    pub duration_seconds: i64,
    #[serde(default)]
    pub reason: Option<String>,
}

/// `POST /communities/{id}/bans` 请求体（契约 v5.2）
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BanMemberRequest {
    pub user_id: String,
    #[serde(default)]
    pub reason: Option<String>,
}

/// `POST /works/{id}/views` 响应
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewCounted {
    pub counted: bool,
}

/// `PUT /works/{id}/save` 响应
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveState {
    pub saved: bool,
}

/// `PUT /works/{id}/like` 响应
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LikeState {
    pub liked: bool,
}

/// `/healthz`（不在契约内，运维用）。
#[derive(Debug, Serialize)]
pub struct Health {
    pub status: &'static str,
    pub db: &'static str,
    pub version: &'static str,
}

/// `#/components/schemas/Comment`
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    pub id: String,
    pub article_id: String,
    pub author_id: String,
    pub parent_id: Option<String>,
    pub reply_to_user_id: Option<String>,
    pub reply_to_nickname: Option<String>,
    pub body: String,
    pub likes: i32,
    pub liked: bool,
    #[serde(with = "ts::option")]
    pub edited_at: Option<OffsetDateTime>,
    #[serde(with = "ts")]
    pub created_at: OffsetDateTime,
    pub author: User,
}

/// `#/components/schemas/CommentThread`
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommentThread {
    pub comment: Comment,
    pub replies: Vec<Comment>,
}

/// `PATCH /moderation/users/{id}/role` 请求体（契约 v4.0）。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeRoleRequest {
    pub role: String,
}

/// `PATCH /comments/{id}` 请求体（契约 v3.0）。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCommentRequest {
    pub body: String,
}

/// `PUT /comments/{id}/like` 响应。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommentLikeState {
    pub liked: bool,
}

/// `POST /comments/{id}/reports` 请求体。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateReportRequest {
    pub reason: String,
}

/// `#/components/schemas/Report.status`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "report_status", rename_all = "lowercase")]
pub enum ReportStatus {
    Pending,
    Resolved,
    Dismissed,
}

/// `#/components/schemas/ReportTarget`（契约 v5.3）
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportTarget {
    #[serde(rename = "type")]
    pub target_type: String,
    pub work_id: Option<String>,
    pub work_title: Option<String>,
    pub author_id: Option<String>,
    pub body: Option<String>,
    pub excerpt: Option<String>,
}

/// `#/components/schemas/Report`
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub id: String,
    pub community_id: String,
    pub target_type: String,
    pub target_id: String,
    pub reason: String,
    pub status: ReportStatus,
    #[serde(with = "ts")]
    pub created_at: OffsetDateTime,
    #[serde(with = "ts::option")]
    pub reviewed_at: Option<OffsetDateTime>,
    pub note: Option<String>,
    pub target: Option<ReportTarget>,
}

/// `POST /moderation/reports/{id}/resolve` 请求体。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolveReportRequest {
    pub decision: String,
    #[serde(default)]
    pub note: Option<String>,
}

/// `POST /works/{id}/comments` 请求体（契约只强制 `body`）。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddCommentRequest {
    pub body: String,
    #[serde(default)]
    pub parent_id: Option<String>,
}

/// `#/components/schemas/Badge`
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Badge {
    pub grant_id: String,
    pub rule_id: String,
    pub name: String,
    pub influence: i32,
    #[serde(with = "ts")]
    pub awarded_at: OffsetDateTime,
    pub article_id: String,
}

/// `#/components/schemas/ProfileStats`
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileStats {
    pub work_count: i64,
    pub article_count: i64,
    pub video_count: i64,
    pub total_unique_views: i64,
    pub total_saves: i64,
}

/// `#/components/schemas/MyProfile`
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MyProfile {
    pub user: User,
    pub preview: Vec<Badge>,
    pub wall: Vec<Badge>,
    pub stats: ProfileStats,
}

/// `#/components/schemas/PersonDetail`
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonDetail {
    pub user: User,
    pub badges: Vec<Badge>,
    pub total_badges: i64,
    pub connected: bool,
    pub already_reacted: bool,
    pub community_name: String,
}

/// `PATCH /me` 请求体（契约要求两个字段都传）。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProfileRequest {
    pub nickname: String,
    pub avatar_color: String,
}

/// `POST /users/{id}/reactions` 请求体。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReactionRequest {
    pub kind: String,
}

/// `POST /users/{id}/reactions` 响应。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReactionResult {
    pub connected: bool,
}

/// `#/components/schemas/BadgeRule`
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BadgeRule {
    pub id: String,
    pub name: String,
    pub description: String,
    pub dimension: crate::badges::BadgeDimension,
    pub threshold: i32,
    pub influence: i32,
}

/// `BadgeDetail.snapshot`：派发时的统计快照，不可篡改。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BadgeSnapshot {
    pub views: i64,
    pub unique_views: i64,
    pub saved_by: i32,
}

/// 证据作品（`BadgeDetail.article`，可为 null）。
#[derive(Debug, Serialize)]
pub struct BadgeArticleRef {
    pub id: String,
    pub title: String,
}

/// `#/components/schemas/BadgeDetail`
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BadgeDetail {
    pub badge: Badge,
    pub rule: BadgeRule,
    pub article: Option<BadgeArticleRef>,
    pub snapshot: BadgeSnapshot,
    #[serde(with = "ts")]
    pub awarded_at: OffsetDateTime,
}

/// `#/components/schemas/ActivityEvent.kind`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "activity_kind", rename_all = "lowercase")]
pub enum ActivityKind {
    Article,
    Badge,
}

/// 动态里的作品事件。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityArticle {
    pub id: String,
    pub title: String,
    pub excerpt: String,
    pub cover_url: Option<String>,
    pub cover_color: String,
    pub kind: WorkKind,
    pub unique_views: i64,
    pub saved_by: i32,
    pub likes: i32,
}

/// 动态里的徽章事件。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityBadge {
    pub grant_id: String,
    pub name: String,
    pub influence: i32,
    pub description: String,
    pub article_title: Option<String>,
}

/// `#/components/schemas/ActivityEvent`
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityEvent {
    pub id: String,
    pub kind: ActivityKind,
    #[serde(with = "ts")]
    pub at: OffsetDateTime,
    pub user: User,
    pub article: Option<ActivityArticle>,
    pub badge: Option<ActivityBadge>,
}

/// `GET /me/works` 的查询参数（契约 v1.3）。
#[derive(Debug, Default)]
pub struct MyWorksQuery {
    pub status: Option<String>,
    pub page: crate::api::cursor::PageQuery,
}

impl<S: Send + Sync> axum::extract::FromRequestParts<S> for MyWorksQuery {
    type Rejection = crate::error::ApiError;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        _state: &S,
    ) -> Result<Self, Self::Rejection> {
        let pairs = crate::api::cursor::parse_query(parts.uri.query());
        let status = match crate::api::cursor::query_value(&pairs, "status") {
            Some(Some(value)) if !value.is_empty() => Some(value),
            _ => None,
        };
        let page = crate::api::cursor::page_from_pairs(&pairs)?;
        Ok(MyWorksQuery { status, page })
    }
}

/// `/dev/simulate-reads` 请求体。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SimulateReadsRequest {
    pub article_id: String,
    /// JSON Schema 里 `integer` 允许 `1.0` 这种整值浮点，这里用 f64 接收再校验。
    pub count: f64,
}

/// `/dev/simulate-reads` 响应。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SimulateReadsResult {
    pub unique_views: i64,
}

/// `/dev/advance-day` 响应。
#[derive(Debug, Serialize)]
pub struct GrantedResult {
    pub granted: i64,
}

/// `/dev/switch-user` 请求体。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwitchUserRequest {
    pub user_id: String,
}

/// `POST /works` 请求体（契约 v1.2：创建草稿）。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateWorkRequest {
    pub title: String,
    pub body: String,
    pub kind: WorkKind,
    pub cover_color: String,
    #[serde(default)]
    pub cover_url: Option<String>,
    #[serde(default)]
    pub duration_seconds: Option<i32>,
    #[serde(default)]
    pub question_id: Option<String>,
    #[serde(default)]
    pub community_id: Option<String>,
}

/// `PATCH /works/{id}` 请求体（只改草稿；缺省字段保持原值）。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateWorkRequest {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub cover_color: Option<String>,
    #[serde(default)]
    pub cover_url: Option<String>,
    #[serde(default)]
    pub duration_seconds: Option<i32>,
}

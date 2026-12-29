use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use chrono::{DateTime, Utc};
use matos_core::domain::notification::{NotificationSettings, SettingsUpdate};
use matos_handlers::{ApiError, AppState, Caller};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(TypedPath)]
#[typed_path("/api/v1/me/notifications")]
pub struct NotificationsPath;

#[derive(Debug, Serialize, ToSchema)]
pub struct NotificationSettingsResponse {
    pub email: Option<String>,
    pub email_enabled: bool,
    /// The member's Slack user id, e.g. U0123ABCD.
    pub slack_user_id: Option<String>,
    pub slack_enabled: bool,
    pub notify_approvals: bool,
    pub notify_questions: bool,
    pub notify_failed_runs: bool,
    /// Off by default: only the card title and a link leave Matos.
    pub include_content: bool,
    /// Null until the member saves their settings.
    pub updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateNotificationSettingsRequest {
    /// Blank clears it; required to enable email.
    pub email: Option<String>,
    pub email_enabled: bool,
    /// `^[UW][A-Z0-9]{8,11}$`; blank clears it; required to enable Slack.
    pub slack_user_id: Option<String>,
    pub slack_enabled: bool,
    pub notify_approvals: bool,
    pub notify_questions: bool,
    pub notify_failed_runs: bool,
    /// Adds the approval or question summary (500 characters at most) to the messages.
    pub include_content: bool,
}

impl From<NotificationSettings> for NotificationSettingsResponse {
    fn from(settings: NotificationSettings) -> Self {
        Self {
            email: settings.email,
            email_enabled: settings.email_enabled,
            slack_user_id: settings.slack_user_id,
            slack_enabled: settings.slack_enabled,
            notify_approvals: settings.notify_approvals,
            notify_questions: settings.notify_questions,
            notify_failed_runs: settings.notify_failed_runs,
            include_content: settings.include_content,
            updated_at: settings.updated_at,
        }
    }
}

impl From<UpdateNotificationSettingsRequest> for SettingsUpdate {
    fn from(request: UpdateNotificationSettingsRequest) -> Self {
        Self {
            email: request.email,
            email_enabled: request.email_enabled,
            slack_user_id: request.slack_user_id,
            slack_enabled: request.slack_enabled,
            notify_approvals: request.notify_approvals,
            notify_questions: request.notify_questions,
            notify_failed_runs: request.notify_failed_runs,
            include_content: request.include_content,
        }
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/me/notifications",
    operation_id = "getMyNotificationSettings",
    tag = super::TAG,
    responses(
        (status = 200, description = "How the caller hears of approvals, agent questions and failed runs waiting for them; the defaults until they save", body = NotificationSettingsResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "Agents have no notification settings", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn get_handler(
    _: NotificationsPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<NotificationSettingsResponse>, ApiError> {
    let settings = state
        .usecase
        .notification_settings(caller.subject())
        .await?;
    Ok(Json(settings.into()))
}

#[utoipa::path(
    put,
    path = "/api/v1/me/notifications",
    operation_id = "setMyNotificationSettings",
    tag = super::TAG,
    request_body = UpdateNotificationSettingsRequest,
    responses(
        (status = 200, description = "The caller's new settings", body = NotificationSettingsResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "Agents have no notification settings", body = matos_handlers::errors::ApiErrorResponse),
        (status = 422, description = "An invalid email or Slack user id, or a channel enabled without its address", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn put_handler(
    _: NotificationsPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Json(request): Json<UpdateNotificationSettingsRequest>,
) -> Result<Json<NotificationSettingsResponse>, ApiError> {
    let settings = state
        .usecase
        .update_notification_settings(caller.subject(), request.into())
        .await?;
    Ok(Json(settings.into()))
}

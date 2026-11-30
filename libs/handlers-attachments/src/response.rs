use chrono::{DateTime, Utc};
use matos_core::domain::attachment::Attachment;
use serde::Serialize;
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct AttachmentResponse {
    pub id: Uuid,
    pub name: String,
    pub media_type: String,
    pub size_bytes: u64,
    pub created_at: DateTime<Utc>,
}

impl From<&Attachment> for AttachmentResponse {
    fn from(attachment: &Attachment) -> Self {
        Self {
            id: attachment.id.0,
            name: attachment.name.clone(),
            media_type: attachment.media_type.as_str().to_owned(),
            size_bytes: attachment.size_bytes,
            created_at: attachment.created_at,
        }
    }
}

impl From<Attachment> for AttachmentResponse {
    fn from(attachment: Attachment) -> Self {
        Self::from(&attachment)
    }
}

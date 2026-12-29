pub mod ports;
pub mod reading;
pub mod service;
pub mod video;

use bytes::Bytes;
use chrono::{DateTime, Utc};
use matos_common::{CardCommentId, CardId, ConversationMessageId, CoreError, OrganizationId};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use self::video::VideoMime;
use crate::domain::transcription::AudioMime;

pub const DEFAULT_MAX_BYTES: u64 = 10 * 1024 * 1024;
pub const MAX_PER_MESSAGE: usize = 5;
pub const FREE_LIFETIME_HOURS: i64 = 24;
pub const NAME_MAX_CHARS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AttachmentId(pub Uuid);

impl AttachmentId {
    pub fn new() -> Self {
        Self(Uuid::now_v7())
    }
}

impl Default for AttachmentId {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Display for AttachmentId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaType {
    Pdf,
    Png,
    Jpeg,
    Webp,
    Audio(AudioMime),
    Video(VideoMime),
}

impl MediaType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pdf => "application/pdf",
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Webp => "image/webp",
            Self::Audio(mime) => mime.as_str(),
            Self::Video(mime) => mime.as_str(),
        }
    }

    pub fn sniff(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(b"%PDF-") {
            Some(Self::Pdf)
        } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(Self::Png)
        } else if bytes.starts_with(b"\xff\xd8\xff") {
            Some(Self::Jpeg)
        } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
            Some(Self::Webp)
        } else {
            VideoMime::sniff(bytes)
                .map(Self::Video)
                .or_else(|| AudioMime::sniff(bytes).map(Self::Audio))
        }
    }
}

impl TryFrom<&str> for MediaType {
    type Error = CoreError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "application/pdf" => Ok(Self::Pdf),
            "image/png" => Ok(Self::Png),
            "image/jpeg" => Ok(Self::Jpeg),
            "image/webp" => Ok(Self::Webp),
            other => VideoMime::from_content_type(other)
                .map(Self::Video)
                .or_else(|| AudioMime::from_content_type(other).map(Self::Audio))
                .ok_or_else(|| CoreError::Internal(format!("unknown media type {other}"))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attachment {
    pub id: AttachmentId,
    pub organization_id: OrganizationId,
    pub card_id: Option<CardId>,
    pub comment_id: Option<CardCommentId>,
    pub message_id: Option<ConversationMessageId>,
    pub name: String,
    pub media_type: MediaType,
    pub size_bytes: u64,
    pub sha256: String,
    pub storage_key: String,
    pub created_by_subject: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Home {
    Card(CardId),
    Comment(CardId, CardCommentId),
    Message(ConversationMessageId),
}

#[derive(Debug, Clone)]
pub struct Upload {
    pub name: String,
    pub bytes: Bytes,
}

#[derive(Debug)]
pub enum UploadError {
    TooLarge { max_bytes: u64 },
    UnsupportedType,
    NotConfigured,
    Core(CoreError),
}

impl From<CoreError> for UploadError {
    fn from(error: CoreError) -> Self {
        Self::Core(error)
    }
}

pub fn store_key(organization_id: OrganizationId, id: AttachmentId) -> String {
    format!("{organization_id}/{id}")
}

pub fn effective_limit(organization_max: u64, hard_max: u64) -> u64 {
    organization_max.min(hard_max)
}

pub fn checked_limit(max_bytes: u64, hard_max: u64) -> Result<u64, CoreError> {
    if max_bytes == 0 || max_bytes > hard_max {
        return Err(CoreError::Invalid(format!(
            "the limit must be between 1 and {hard_max} bytes"
        )));
    }
    Ok(max_bytes)
}

fn clean_name(raw: &str) -> String {
    let name = raw.rsplit(['/', '\\']).next().unwrap_or_default().trim();
    let name: String = name.chars().take(NAME_MAX_CHARS).collect();
    if name.is_empty() {
        "file".to_owned()
    } else {
        name
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

impl Home {
    pub fn card_id(self) -> Option<CardId> {
        match self {
            Self::Card(card_id) | Self::Comment(card_id, _) => Some(card_id),
            Self::Message(_) => None,
        }
    }

    pub fn comment_id(self) -> Option<CardCommentId> {
        match self {
            Self::Comment(_, comment_id) => Some(comment_id),
            Self::Card(_) | Self::Message(_) => None,
        }
    }

    pub fn message_id(self) -> Option<ConversationMessageId> {
        match self {
            Self::Message(message_id) => Some(message_id),
            Self::Card(_) | Self::Comment(..) => None,
        }
    }
}

impl Attachment {
    pub fn is_free(&self) -> bool {
        self.card_id.is_none() && self.message_id.is_none()
    }

    pub fn one_line_name(&self) -> String {
        self.name
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .take(NAME_MAX_CHARS)
            .collect()
    }

    pub fn size_kib(&self) -> u64 {
        self.size_bytes.div_ceil(1024)
    }

    pub fn free(
        organization_id: OrganizationId,
        author: &str,
        upload: Upload,
        limit: u64,
        now: DateTime<Utc>,
    ) -> Result<Self, UploadError> {
        let size_bytes = upload.bytes.len() as u64;
        if size_bytes > limit {
            return Err(UploadError::TooLarge { max_bytes: limit });
        }
        let media_type = MediaType::sniff(&upload.bytes).ok_or(UploadError::UnsupportedType)?;
        let id = AttachmentId::new();
        let digest = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, &upload.bytes);
        Ok(Self {
            id,
            organization_id,
            card_id: None,
            comment_id: None,
            message_id: None,
            name: clean_name(&upload.name),
            media_type,
            size_bytes,
            sha256: hex(digest.as_ref()),
            storage_key: store_key(organization_id, id),
            created_by_subject: author.to_owned(),
            created_at: now,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const JPEG: &[u8] = b"\xff\xd8\xff\xe0\x00\x10JFIF";

    fn upload(name: &str, bytes: &'static [u8]) -> Upload {
        Upload {
            name: name.into(),
            bytes: Bytes::from_static(bytes),
        }
    }

    #[test]
    fn the_content_decides_the_type_never_the_name() {
        assert_eq!(MediaType::sniff(b"%PDF-1.4"), Some(MediaType::Pdf));
        assert_eq!(
            MediaType::sniff(b"\x89PNG\r\n\x1a\nx"),
            Some(MediaType::Png)
        );
        assert_eq!(MediaType::sniff(JPEG), Some(MediaType::Jpeg));
        assert_eq!(
            MediaType::sniff(b"RIFF\x24\x00\x00\x00WEBPVP8 "),
            Some(MediaType::Webp)
        );
        assert_eq!(
            MediaType::sniff(b"RIFF\x24\x00\x00\x00WAVEfmt "),
            Some(MediaType::Audio(AudioMime::Wav))
        );
        assert_eq!(MediaType::sniff(b"GIF89a"), None);
        assert_eq!(MediaType::sniff(b"MZ\x90\x00"), None);
        assert_eq!(MediaType::sniff(b""), None);
    }

    #[test]
    fn media_types_round_trip() {
        for media in [
            MediaType::Pdf,
            MediaType::Png,
            MediaType::Jpeg,
            MediaType::Webp,
            MediaType::Audio(AudioMime::Mpeg),
            MediaType::Audio(AudioMime::Mp4),
            MediaType::Audio(AudioMime::Wav),
            MediaType::Audio(AudioMime::Webm),
            MediaType::Audio(AudioMime::Ogg),
            MediaType::Audio(AudioMime::Aac),
            MediaType::Video(VideoMime::Mp4),
            MediaType::Video(VideoMime::Webm),
        ] {
            assert_eq!(MediaType::try_from(media.as_str()).unwrap(), media);
        }
        assert!(MediaType::try_from("image/gif").is_err());
    }

    #[test]
    fn a_free_attachment_is_checked_and_keyed_by_organization_and_id() {
        let organization = OrganizationId::new();
        let file = Attachment::free(
            organization,
            "ann",
            upload("..\\dir/report.pdf", b"%PDF-1.4"),
            100,
            Utc::now(),
        )
        .unwrap();
        assert_eq!(file.name, "report.pdf");
        assert_eq!(file.card_id, None);
        assert_eq!(file.storage_key, format!("{organization}/{}", file.id));
        assert_eq!(file.sha256.len(), 64);
        assert_eq!(file.size_bytes, 8);

        let big = Attachment::free(
            organization,
            "ann",
            upload("a.pdf", b"%PDF-1.4"),
            7,
            Utc::now(),
        );
        assert!(matches!(big, Err(UploadError::TooLarge { max_bytes: 7 })));
        let gif = Attachment::free(
            organization,
            "ann",
            upload("a.png", b"GIF89a"),
            7,
            Utc::now(),
        );
        assert!(matches!(gif, Err(UploadError::UnsupportedType)));
    }

    #[test]
    fn the_organization_limit_stays_under_the_hard_one() {
        assert_eq!(effective_limit(10, 5), 5);
        assert_eq!(effective_limit(3, 5), 3);
        assert!(checked_limit(0, 5).is_err());
        assert!(checked_limit(6, 5).is_err());
        assert_eq!(checked_limit(5, 5).unwrap(), 5);
    }
}

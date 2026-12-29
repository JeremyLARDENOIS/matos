use bytes::Bytes;
use matos_common::{CoreError, OrganizationId};
use matos_macros::transactional;

use super::{
    MatosUseCase, document::PreparedDocumentReading, transcription::PreparedTranscription,
};
use crate::domain::{
    attachment::{
        Attachment, AttachmentId,
        ports::{AttachmentRepository, AttachmentStore, FileReaders},
        reading::{AttachmentReading, Readable},
    },
    authorization::Subject,
    document::{MAX_PDF_BYTES, PdfDocument, ReadError},
    transcription::{AudioClip, AudioMime, MAX_AUDIO_BYTES, TranscribeError},
};

#[derive(Debug, Default)]
pub(super) struct PreparedReaders {
    pub document: Option<PreparedDocumentReading>,
    pub recording: Option<PreparedTranscription>,
}

impl From<TranscribeError> for ReadError {
    fn from(error: TranscribeError) -> Self {
        match error {
            TranscribeError::NotConfigured => Self::NotConfigured,
            TranscribeError::Provider(message) => Self::Provider(message),
            TranscribeError::Core(error) => Self::Core(error),
        }
    }
}

impl MatosUseCase {
    pub(super) async fn readers_for_run(
        &self,
        organization_id: OrganizationId,
        initiated_by: Option<&str>,
    ) -> Result<PreparedReaders, CoreError> {
        Ok(PreparedReaders {
            document: self.reader_for_run(organization_id, initiated_by).await?,
            recording: self
                .transcriber_for_run(organization_id, initiated_by)
                .await?,
        })
    }

    pub(super) async fn readers_for_member(
        &self,
        member: Subject,
        kind: Readable,
    ) -> Result<PreparedReaders, ReadError> {
        let mut readers = PreparedReaders::default();
        match kind {
            Readable::Document => {
                readers.document = assigned(self.prepare_document_reading(member).await)?;
            }
            Readable::Recording(_) => {
                let prepared = self.prepare_transcription(member).await;
                readers.recording = assigned(prepared.map_err(ReadError::from))?;
            }
        }
        Ok(readers)
    }

    pub(super) async fn read_attached_file<F: FileReaders>(
        &self,
        organization_id: OrganizationId,
        file: &Attachment,
        kind: Readable,
        readers: &PreparedReaders,
        factories: &F,
    ) -> Result<AttachmentReading, ReadError> {
        if let Some(reading) = self.kept_reading(organization_id, file.id).await? {
            return Ok(reading);
        }
        let reading: AttachmentReading = match kind {
            Readable::Document => {
                let reader = readers.document.clone().ok_or(ReadError::NotConfigured)?;
                let document = PdfDocument {
                    file_name: file.name.clone(),
                    bytes: self.bytes_of(file, MAX_PDF_BYTES).await?,
                };
                self.read_document(reader, document, factories.documents())
                    .await?
                    .into()
            }
            Readable::Recording(mime) => {
                let transcriber = readers.recording.clone().ok_or(ReadError::NotConfigured)?;
                let clip = AudioClip {
                    file_name: heard_as(&file.name, mime),
                    mime,
                    bytes: self.bytes_of(file, MAX_AUDIO_BYTES).await?,
                };
                self.transcribe(transcriber, clip, factories.recordings())
                    .await?
                    .into()
            }
        };
        if let Err(error) = self.keep_reading(file.id, &reading).await {
            tracing::warn!(attachment = %file.id, %error, "the text of an attachment was not kept");
        }
        Ok(reading)
    }

    async fn bytes_of(&self, file: &Attachment, max: usize) -> Result<Bytes, ReadError> {
        if file.size_bytes > max as u64 {
            return Err(ReadError::Provider(format!(
                "the file is over {} MiB",
                max / 1024 / 1024
            )));
        }
        let storage = &self.attachment_setup()?.storage;
        Ok(storage.get(&file.storage_key).await?)
    }

    #[transactional(attachment)]
    pub(super) async fn attachment_of(
        &self,
        organization_id: OrganizationId,
        id: AttachmentId,
    ) -> Result<Option<Attachment>, CoreError> {
        let mut attachment_repository = attachment_repository;
        attachment_repository.find(organization_id, id).await
    }

    #[transactional(attachment)]
    async fn kept_reading(
        &self,
        organization_id: OrganizationId,
        id: AttachmentId,
    ) -> Result<Option<AttachmentReading>, CoreError> {
        let mut attachment_repository = attachment_repository;
        attachment_repository.reading(organization_id, id).await
    }

    #[transactional(attachment)]
    async fn keep_reading(
        &self,
        id: AttachmentId,
        reading: &AttachmentReading,
    ) -> Result<(), CoreError> {
        let mut attachment_repository = attachment_repository;
        attachment_repository.keep_reading(id, reading).await
    }
}

fn assigned<P>(prepared: Result<P, ReadError>) -> Result<Option<P>, ReadError> {
    match prepared {
        Ok(reader) => Ok(Some(reader)),
        Err(ReadError::NotConfigured) => Ok(None),
        Err(error) => Err(error),
    }
}

fn heard_as(name: &str, mime: AudioMime) -> String {
    if AudioMime::from_file_name(name) == Some(mime) {
        name.to_owned()
    } else {
        format!("{name}.{}", mime.extension())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_is_sent_under_a_name_that_says_its_format() {
        assert_eq!(heard_as("point.mp3", AudioMime::Mpeg), "point.mp3");
        assert_eq!(heard_as("memo", AudioMime::Mp4), "memo.m4a");
        assert_eq!(heard_as("a.wav", AudioMime::Ogg), "a.wav.ogg");
    }
}

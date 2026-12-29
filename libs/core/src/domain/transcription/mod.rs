pub mod ports;

use bytes::Bytes;
use matos_common::CoreError;

use crate::domain::provider::ModelRef;

pub const MAX_AUDIO_BYTES: usize = 25 * 1024 * 1024;

const EBML_HEADER_BYTES: usize = 64;
const WEBM_DOCTYPE: &[u8] = b"webm";
const MP4_BRANDS: [&[u8]; 6] = [b"M4A ", b"M4B ", b"mp4", b"iso", b"3gp", b"dash"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioMime {
    Mpeg,
    Mp4,
    Wav,
    Webm,
    Ogg,
    Aac,
}

#[derive(Clone)]
pub struct AudioClip {
    pub file_name: String,
    pub mime: AudioMime,
    pub bytes: Bytes,
}

impl std::fmt::Debug for AudioClip {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioClip")
            .field("file_name", &self.file_name)
            .field("mime", &self.mime)
            .field("len", &self.bytes.len())
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeakerTurn {
    pub speaker: String,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TranscriptionText {
    pub text: String,
    pub turns: Vec<SpeakerTurn>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transcription {
    pub text: String,
    pub turns: Vec<SpeakerTurn>,
    pub model: ModelRef,
}

#[derive(Debug, thiserror::Error)]
pub enum TranscribeError {
    #[error("no transcriber is assigned for this organization")]
    NotConfigured,
    #[error("{0}")]
    Provider(String),
    #[error(transparent)]
    Core(#[from] CoreError),
}

impl AudioMime {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mpeg => "audio/mpeg",
            Self::Mp4 => "audio/mp4",
            Self::Wav => "audio/wav",
            Self::Webm => "audio/webm",
            Self::Ogg => "audio/ogg",
            Self::Aac => "audio/aac",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Mpeg => "mp3",
            Self::Mp4 => "m4a",
            Self::Wav => "wav",
            Self::Webm => "webm",
            Self::Ogg => "ogg",
            Self::Aac => "aac",
        }
    }

    pub fn sniff(bytes: &[u8]) -> Option<Self> {
        match bytes {
            _ if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WAVE") => Some(Self::Wav),
            [b'O', b'g', b'g', b'S', ..] => Some(Self::Ogg),
            [b'I', b'D', b'3', ..] => Some(Self::Mpeg),
            [0x1a, 0x45, 0xdf, 0xa3, header @ ..] => header[..EBML_HEADER_BYTES.min(header.len())]
                .windows(WEBM_DOCTYPE.len())
                .any(|window| window == WEBM_DOCTYPE)
                .then_some(Self::Webm),
            [_, _, _, _, b'f', b't', b'y', b'p', brand @ ..] => MP4_BRANDS
                .iter()
                .any(|known| brand.starts_with(known))
                .then_some(Self::Mp4),
            [0xff, second, third, ..] if second & 0xf6 == 0xf0 && (third >> 2) & 0xf <= 12 => {
                Some(Self::Aac)
            }
            [0xff, second, third, ..] if is_mp3_frame(*second, *third) => Some(Self::Mpeg),
            _ => None,
        }
    }

    pub fn from_file_name(name: &str) -> Option<Self> {
        let (_, extension) = name.rsplit_once('.')?;
        match extension.to_ascii_lowercase().as_str() {
            "mp3" => Some(Self::Mpeg),
            "m4a" | "mp4" => Some(Self::Mp4),
            "wav" => Some(Self::Wav),
            "webm" => Some(Self::Webm),
            "ogg" => Some(Self::Ogg),
            "aac" => Some(Self::Aac),
            _ => None,
        }
    }

    pub fn from_content_type(content_type: &str) -> Option<Self> {
        let essence = content_type
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        match essence.as_str() {
            "audio/mpeg" | "audio/mp3" => Some(Self::Mpeg),
            "audio/mp4" | "audio/m4a" | "audio/x-m4a" => Some(Self::Mp4),
            "audio/wav" | "audio/x-wav" | "audio/wave" => Some(Self::Wav),
            "audio/webm" | "video/webm" => Some(Self::Webm),
            "audio/ogg" | "application/ogg" => Some(Self::Ogg),
            "audio/aac" | "audio/x-aac" | "audio/aacp" => Some(Self::Aac),
            _ => None,
        }
    }
}

fn is_mp3_frame(second: u8, third: u8) -> bool {
    let synchronized = second & 0xe0 == 0xe0;
    let known_version = second & 0x18 != 0x08;
    let layer_three = second & 0x06 == 0x02;
    let known_bitrate = !matches!(third >> 4, 0x0 | 0xf);
    let known_rate = third & 0x0c != 0x0c;
    synchronized && known_version && layer_three && known_bitrate && known_rate
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_content_names_the_format() {
        let heard: [(&[u8], AudioMime); 10] = [
            (b"ID3\x04\x00\x00", AudioMime::Mpeg),
            (b"\xff\xfb\x90\x64", AudioMime::Mpeg),
            (b"\xff\xf3\x40\xc0", AudioMime::Mpeg),
            (b"\xff\xf1\x50\x80", AudioMime::Aac),
            (b"\x00\x00\x00\x1cftypM4A \x00", AudioMime::Mp4),
            (b"\x00\x00\x00\x18ftypmp42\x00", AudioMime::Mp4),
            (b"\x00\x00\x00\x18ftypisom\x00", AudioMime::Mp4),
            (b"RIFF\x24\x00\x00\x00WAVEfmt ", AudioMime::Wav),
            (b"OggS\x00\x02", AudioMime::Ogg),
            (
                b"\x1a\x45\xdf\xa3\x9f\x42\x86\x81\x01\x42\x82\x84webm",
                AudioMime::Webm,
            ),
        ];
        for (bytes, mime) in heard {
            assert_eq!(AudioMime::sniff(bytes), Some(mime), "{bytes:x?}");
        }
        let silent: [&[u8]; 10] = [
            b"",
            b"\xff",
            b"\xff\xd8\xff\xe0",
            b"\xff\xfeh\x00i\x00",
            b"\xff\xff\xff\xff",
            b"\x00\x00\x00\x18ftypheic\x00",
            b"\x00\x00\x00\x18ftypavif\x00",
            b"\x00\x00\x00\x14ftypqt  \x00",
            b"\x1a\x45\xdf\xa3\x42\x82\x88matroska",
            b"MZ\x90\x00",
        ];
        for bytes in silent {
            assert_eq!(AudioMime::sniff(bytes), None, "{bytes:x?}");
        }
    }

    #[test]
    fn each_format_has_the_extension_it_is_recognized_by() {
        for mime in [
            AudioMime::Mpeg,
            AudioMime::Mp4,
            AudioMime::Wav,
            AudioMime::Webm,
            AudioMime::Ogg,
            AudioMime::Aac,
        ] {
            let name = format!("a.{}", mime.extension());
            assert_eq!(AudioMime::from_file_name(&name), Some(mime));
        }
    }

    #[test]
    fn debug_shows_the_name_the_type_and_the_length_but_never_the_bytes() {
        let clip = AudioClip {
            file_name: "a.mp3".into(),
            mime: AudioMime::Mpeg,
            bytes: Bytes::from_static(b"SECRET-AUDIO"),
        };
        let shown = format!("{clip:?}");
        assert!(shown.contains("a.mp3") && shown.contains("Mpeg") && shown.contains("12"));
        assert!(!shown.contains("SECRET") && !shown.contains("83"));
    }

    #[test]
    fn the_extension_names_the_format() {
        let cases = [
            ("a.mp3", AudioMime::Mpeg),
            ("a.M4A", AudioMime::Mp4),
            ("a.wav", AudioMime::Wav),
            ("réunion.final.webm", AudioMime::Webm),
            ("a.ogg", AudioMime::Ogg),
            ("vocal.AAC", AudioMime::Aac),
        ];
        for (name, mime) in cases {
            assert_eq!(AudioMime::from_file_name(name), Some(mime), "{name}");
        }
        assert_eq!(AudioMime::from_file_name("a.txt"), None);
        assert_eq!(AudioMime::from_file_name("mp3"), None);
    }

    #[test]
    fn the_content_type_names_the_format_without_its_parameters() {
        assert_eq!(
            AudioMime::from_content_type("audio/webm; codecs=opus"),
            Some(AudioMime::Webm)
        );
        assert_eq!(
            AudioMime::from_content_type("Audio/X-M4A"),
            Some(AudioMime::Mp4)
        );
        assert_eq!(
            AudioMime::from_content_type("audio/x-aac"),
            Some(AudioMime::Aac)
        );
        assert_eq!(AudioMime::from_content_type("text/plain"), None);
    }
}

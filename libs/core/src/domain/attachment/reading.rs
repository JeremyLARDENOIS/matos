use super::MediaType;
use crate::domain::{
    document::DocumentReading,
    provider::ModelRef,
    transcription::{AudioMime, SpeakerTurn, Transcription},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Readable {
    Document,
    Recording(AudioMime),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extent {
    Pages(usize),
    Voices(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachmentReading {
    pub text: String,
    pub extent: Extent,
    pub model: ModelRef,
}

impl MediaType {
    pub fn readable(self) -> Option<Readable> {
        match self {
            Self::Pdf => Some(Readable::Document),
            Self::Audio(mime) => Some(Readable::Recording(mime)),
            Self::Video(mime) => Some(Readable::Recording(mime.sound())),
            Self::Png | Self::Jpeg | Self::Webp => None,
        }
    }
}

impl From<DocumentReading> for AttachmentReading {
    fn from(reading: DocumentReading) -> Self {
        Self {
            text: reading.text,
            extent: Extent::Pages(reading.pages),
            model: reading.model,
        }
    }
}

impl From<Transcription> for AttachmentReading {
    fn from(transcription: Transcription) -> Self {
        let voices = voices_of(&transcription.turns);
        Self {
            text: if voices.len() > 1 {
                script(&transcription.turns, &voices)
            } else {
                transcription.text
            },
            extent: Extent::Voices(voices.len()),
            model: transcription.model,
        }
    }
}

fn voices_of(turns: &[SpeakerTurn]) -> Vec<&str> {
    let mut voices = Vec::new();
    for turn in turns {
        if !voices.contains(&turn.speaker.as_str()) {
            voices.push(turn.speaker.as_str());
        }
    }
    voices
}

fn script(turns: &[SpeakerTurn], voices: &[&str]) -> String {
    turns
        .iter()
        .map(|turn| {
            let rank = voices.iter().take_while(|voice| **voice != turn.speaker);
            format!("Voix {} : {}", rank.count() + 1, turn.text)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::provider::ProviderKind;

    fn transcribed(turns: &[(&str, &str)]) -> AttachmentReading {
        Transcription {
            text: "Tout à la suite.".into(),
            turns: turns
                .iter()
                .map(|(speaker, text)| SpeakerTurn {
                    speaker: (*speaker).into(),
                    text: (*text).into(),
                })
                .collect(),
            model: ModelRef {
                provider: ProviderKind::Mistral,
                model: "voxtral-mini-latest".into(),
                key: None,
            },
        }
        .into()
    }

    #[test]
    fn a_recording_tells_who_speaks_in_the_order_voices_are_heard() {
        let reading = transcribed(&[
            ("speaker_7", "Bonjour."),
            ("speaker_2", "Salut."),
            ("speaker_7", "On commence ?"),
        ]);

        assert_eq!(
            reading.text,
            "Voix 1 : Bonjour.\nVoix 2 : Salut.\nVoix 1 : On commence ?"
        );
        assert_eq!(reading.extent, Extent::Voices(2));
    }

    #[test]
    fn a_lone_voice_or_voices_the_model_did_not_separate_keep_the_plain_text() {
        let alone = transcribed(&[("a", "Tout à"), ("a", "la suite.")]);
        let mixed = transcribed(&[]);

        assert_eq!(alone.text, "Tout à la suite.");
        assert_eq!(alone.extent, Extent::Voices(1));
        assert_eq!(mixed.text, "Tout à la suite.");
        assert_eq!(mixed.extent, Extent::Voices(0));
    }
}

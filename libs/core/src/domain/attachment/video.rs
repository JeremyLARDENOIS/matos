use crate::domain::transcription::AudioMime;

const WEBM_HEADERS_BYTES: usize = 64 * 1024;
const WEBM_CODEC_ID: u8 = 0x86;
const WEBM_VIDEO_CODECS: [&[u8]; 3] = [b"V_VP", b"V_AV1", b"V_MPEG4"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoMime {
    Mp4,
    Webm,
}

impl VideoMime {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mp4 => "video/mp4",
            Self::Webm => "video/webm",
        }
    }

    pub fn from_content_type(content_type: &str) -> Option<Self> {
        match content_type {
            "video/mp4" => Some(Self::Mp4),
            "video/webm" => Some(Self::Webm),
            _ => None,
        }
    }

    pub fn sound(self) -> AudioMime {
        match self {
            Self::Mp4 => AudioMime::Mp4,
            Self::Webm => AudioMime::Webm,
        }
    }

    pub fn sniff(bytes: &[u8]) -> Option<Self> {
        match AudioMime::sniff(bytes)? {
            AudioMime::Mp4 => mp4_shows_pictures(bytes).then_some(Self::Mp4),
            AudioMime::Webm => webm_shows_pictures(bytes).then_some(Self::Webm),
            AudioMime::Mpeg | AudioMime::Wav | AudioMime::Ogg | AudioMime::Aac => None,
        }
    }
}

fn webm_shows_pictures(bytes: &[u8]) -> bool {
    let headers = &bytes[..WEBM_HEADERS_BYTES.min(bytes.len())];
    headers
        .iter()
        .enumerate()
        .filter(|(_, byte)| **byte == WEBM_CODEC_ID)
        .filter_map(|(index, _)| headers.get(index + 2..))
        .any(|codec| {
            WEBM_VIDEO_CODECS
                .iter()
                .any(|known| codec.starts_with(known))
        })
}

fn mp4_shows_pictures(bytes: &[u8]) -> bool {
    boxes_named(bytes, b"moov")
        .flat_map(|movie| boxes_named(movie, b"trak"))
        .flat_map(|track| boxes_named(track, b"mdia"))
        .flat_map(|media| boxes_named(media, b"hdlr"))
        .any(|handler| handler.get(8..12) == Some(b"vide"))
}

fn boxes_named<'a>(bytes: &'a [u8], name: &'static [u8; 4]) -> impl Iterator<Item = &'a [u8]> {
    let mut rest = bytes;
    std::iter::from_fn(move || {
        let (size, kind) = (rest.get(..4)?, rest.get(4..8)?);
        let (header, size) = match u32::from_be_bytes(size.try_into().ok()?) {
            0 => (8, rest.len()),
            1 => {
                let large = rest.get(8..16)?.try_into().ok()?;
                (16, usize::try_from(u64::from_be_bytes(large)).ok()?)
            }
            size => (8, usize::try_from(size).ok()?),
        };
        let body = rest.get(header..size)?;
        rest = &rest[size..];
        Some((kind, body))
    })
    .filter_map(move |(kind, body)| (kind == name).then_some(body))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxed(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let size = u32::try_from(body.len() + 8).unwrap();
        [&size.to_be_bytes()[..], name, body].concat()
    }

    fn track(handler: &[u8; 4]) -> Vec<u8> {
        let handler = boxed(b"hdlr", &[&[0; 8], &handler[..], &[0; 12]].concat());
        boxed(
            b"trak",
            &[boxed(b"tkhd", &[0; 4]), boxed(b"mdia", &handler)].concat(),
        )
    }

    fn mp4(brand: &[u8; 4], before: &[u8], tracks: &[Vec<u8>]) -> Vec<u8> {
        [
            boxed(b"ftyp", &[&brand[..], &[0; 4]].concat()),
            before.to_vec(),
            boxed(b"moov", &tracks.concat()),
        ]
        .concat()
    }

    fn webm(codecs: &[&[u8]]) -> Vec<u8> {
        let mut bytes = b"\x1a\x45\xdf\xa3\x9f\x42\x86\x81\x01\x42\x82\x84webm".to_vec();
        for codec in codecs {
            bytes.extend([0xae, 0x86, 0x80 | u8::try_from(codec.len()).unwrap()]);
            bytes.extend(*codec);
        }
        bytes
    }

    #[test]
    fn an_mp4_is_a_video_when_one_of_its_tracks_shows_pictures() {
        let filmed = mp4(b"isom", &[], &[track(b"soun"), track(b"vide")]);
        assert_eq!(VideoMime::sniff(&filmed), Some(VideoMime::Mp4));

        let heard = mp4(b"M4A ", &[], &[track(b"soun")]);
        assert_eq!(VideoMime::sniff(&heard), None);
    }

    #[test]
    fn the_tracks_are_found_after_the_content_and_never_inside_it() {
        let decoy = boxed(b"mdat", &boxed(b"moov", &track(b"vide")));
        let mut large = b"\x00\x00\x00\x01mdat\x00\x00\x00\x00\x00\x00\x00\x14".to_vec();
        large.extend([0; 4]);

        let heard = mp4(b"isom", &decoy, &[track(b"soun")]);
        assert_eq!(VideoMime::sniff(&heard), None);
        let filmed = mp4(b"isom", &[decoy, large].concat(), &[track(b"vide")]);
        assert_eq!(VideoMime::sniff(&filmed), Some(VideoMime::Mp4));
    }

    #[test]
    fn a_damaged_mp4_is_read_to_its_end_without_failing() {
        let filmed = mp4(b"isom", &[], &[track(b"vide")]);
        for length in 0..filmed.len() {
            assert_eq!(VideoMime::sniff(&filmed[..length]), None, "{length}");
        }
        let tiny = [boxed(b"ftyp", b"isom"), b"\x00\x00\x00\x03moov".to_vec()].concat();
        assert_eq!(VideoMime::sniff(&tiny), None);
    }

    #[test]
    fn a_webm_is_a_video_when_it_names_a_picture_codec() {
        for codec in [&b"V_VP8"[..], b"V_VP9", b"V_AV1", b"V_MPEG4/ISO/AVC"] {
            assert_eq!(
                VideoMime::sniff(&webm(&[b"A_OPUS", codec])),
                Some(VideoMime::Webm)
            );
        }
        assert_eq!(VideoMime::sniff(&webm(&[b"A_OPUS"])), None);
        assert_eq!(VideoMime::sniff(b"OggS\x00\x02"), None);
    }
}

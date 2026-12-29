use aws_lc_rs::digest;
use base64::{Engine, engine::general_purpose::STANDARD};
use chrono::{DateTime, Utc};

/// The most one checkpoint's patch may weigh; a larger one is kept as
/// statistics only.
pub const PATCH_MAX_BYTES: usize = 256 * 1024;
/// The most the patches of one execution may weigh together.
pub const TOTAL_MAX_BYTES: usize = 4 * 1024 * 1024;
pub const FILES_MAX: usize = 200;
pub const PER_RUN_MAX: usize = 500;
const ENCODED_MAX_BYTES: usize = PATCH_MAX_BYTES.div_ceil(3) * 4 + 4;
const TOOL_MAX_CHARS: usize = 40;
const PATH_MAX_CHARS: usize = 1024;

/// What the task said about one checkpoint, once its chunks are rebuilt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewCheckpoint {
    pub seq: i32,
    pub tool: String,
    pub files: Vec<String>,
    pub insertions: i32,
    pub deletions: i32,
    pub patch: String,
    pub truncated: bool,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckpointSummary {
    pub seq: i32,
    pub tool: String,
    pub files: Vec<String>,
    pub insertions: i32,
    pub deletions: i32,
    pub truncated: bool,
    pub patch_bytes: i64,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checkpoint {
    pub summary: CheckpointSummary,
    pub patch: String,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckpointEnd {
    pub tool: String,
    pub files: Vec<String>,
    pub insertions: u64,
    pub deletions: u64,
    pub sha256: String,
    pub bytes: u64,
    pub truncated: bool,
}

/// Rebuilds one checkpoint's patch from the chunks of the task's output and
/// checks it against the digest the entrypoint computed.
#[derive(Debug, Clone, Default)]
pub struct CheckpointAssembler {
    encoded: String,
    overflow: bool,
    ended: Option<CheckpointEnd>,
}

impl CheckpointAssembler {
    pub fn chunk(&mut self, data: &str) {
        if self.ended.is_some() || self.overflow {
            return;
        }
        if self.encoded.len() + data.len() > ENCODED_MAX_BYTES {
            self.overflow = true;
            self.encoded = String::new();
            return;
        }
        self.encoded.push_str(data.trim());
    }

    pub fn end(&mut self, end: CheckpointEnd) {
        if self.ended.is_none() {
            self.ended = Some(end);
        }
    }

    /// The checkpoint, or the reason it cannot be trusted.
    pub fn build(&self, seq: i32) -> Result<NewCheckpoint, String> {
        let Some(end) = &self.ended else {
            return Err("the end of the checkpoint never came".into());
        };
        if self.overflow {
            return Err("the patch is over the cap".into());
        }
        let decoded = STANDARD
            .decode(self.encoded.as_bytes())
            .map_err(|_| "the patch is not valid base64".to_owned())?;
        if decoded.len() > PATCH_MAX_BYTES {
            return Err("the patch is over the cap".into());
        }
        if u64::try_from(decoded.len()).ok() != Some(end.bytes) {
            return Err("the size of the patch does not match".into());
        }
        let sha = hex(digest::digest(&digest::SHA256, &decoded).as_ref());
        if sha != end.sha256.trim().to_ascii_lowercase() {
            return Err("the checksum of the patch does not match".into());
        }
        let patch = String::from_utf8_lossy(&decoded).replace('\0', "");
        Ok(NewCheckpoint {
            seq,
            tool: end.tool.chars().take(TOOL_MAX_CHARS).collect(),
            files: end
                .files
                .iter()
                .take(FILES_MAX)
                .map(|path| path.chars().take(PATH_MAX_CHARS).collect())
                .collect(),
            insertions: clamp(end.insertions),
            deletions: clamp(end.deletions),
            patch,
            truncated: end.truncated,
            sha256: sha,
        })
    }
}

fn clamp(value: u64) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Keeps the total weight of the patches under the cap: a patch that would
/// pass it is emptied and marked truncated, its statistics kept.
pub fn cap_total(checkpoints: &mut [NewCheckpoint]) {
    let mut total = 0usize;
    for checkpoint in checkpoints {
        if total + checkpoint.patch.len() > TOTAL_MAX_BYTES {
            checkpoint.patch = String::new();
            checkpoint.truncated = true;
        } else {
            total += checkpoint.patch.len();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sha(bytes: &[u8]) -> String {
        hex(digest::digest(&digest::SHA256, bytes).as_ref())
    }

    fn end_of(patch: &[u8]) -> CheckpointEnd {
        CheckpointEnd {
            tool: "Edit".into(),
            files: vec!["a.txt".into()],
            insertions: 2,
            deletions: 1,
            sha256: sha(patch),
            bytes: patch.len() as u64,
            truncated: false,
        }
    }

    fn sent(patch: &[u8], chunk: usize) -> CheckpointAssembler {
        let mut assembler = CheckpointAssembler::default();
        for piece in STANDARD.encode(patch).as_bytes().chunks(chunk) {
            assembler.chunk(std::str::from_utf8(piece).unwrap());
        }
        assembler.end(end_of(patch));
        assembler
    }

    #[test]
    fn spec_ckpt_4_chunks_rebuild_the_patch_whatever_their_size() {
        let patch = "diff --git a/a b/a\n-un\n+deux é\n".repeat(40);
        for chunk in [1, 3, 7, 4096] {
            let built = sent(patch.as_bytes(), chunk).build(2).unwrap();
            assert_eq!(built.patch, patch, "{chunk}");
            assert_eq!(built.seq, 2);
            assert_eq!(built.tool, "Edit");
            assert_eq!(built.files, vec!["a.txt".to_owned()]);
            assert_eq!((built.insertions, built.deletions), (2, 1));
            assert_eq!(built.sha256, sha(patch.as_bytes()));
        }
    }

    #[test]
    fn spec_ckpt_4_a_missing_chunk_is_refused() {
        let patch = "x".repeat(300);
        let encoded = STANDARD.encode(&patch);
        let mut assembler = CheckpointAssembler::default();
        let pieces: Vec<&str> = encoded
            .as_bytes()
            .chunks(100)
            .map(|piece| std::str::from_utf8(piece).unwrap())
            .collect();
        assembler.chunk(pieces[0]);
        assembler.chunk(pieces[2]);
        assembler.end(end_of(patch.as_bytes()));
        assert!(assembler.build(1).is_err());
    }

    #[test]
    fn spec_ckpt_4_a_wrong_checksum_or_size_is_refused() {
        let mut tampered = CheckpointAssembler::default();
        tampered.chunk(&STANDARD.encode("autre"));
        let mut end = end_of(b"autre");
        end.sha256 = sha(b"patch");
        tampered.end(end);
        assert!(tampered.build(1).unwrap_err().contains("checksum"));

        let mut short = CheckpointAssembler::default();
        short.chunk(&STANDARD.encode("patch"));
        let mut end = end_of(b"patch");
        end.bytes = 99;
        short.end(end);
        assert!(short.build(1).unwrap_err().contains("size"));
    }

    #[test]
    fn spec_ckpt_4_chunks_without_an_end_are_refused() {
        let mut assembler = CheckpointAssembler::default();
        assembler.chunk(&STANDARD.encode("moitié"));
        assert!(assembler.build(1).is_err());
    }

    #[test]
    fn spec_ckpt_5_a_truncated_checkpoint_keeps_its_statistics_and_no_patch() {
        let mut assembler = CheckpointAssembler::default();
        let mut end = end_of(b"");
        end.truncated = true;
        end.insertions = 9000;
        assembler.end(end);
        let built = assembler.build(3).unwrap();
        assert!(built.truncated);
        assert!(built.patch.is_empty());
        assert_eq!(built.insertions, 9000);
    }

    #[test]
    fn spec_ckpt_5_more_than_the_patch_cap_is_refused_without_being_kept() {
        let mut assembler = CheckpointAssembler::default();
        let piece = "A".repeat(64 * 1024);
        for _ in 0..(ENCODED_MAX_BYTES / piece.len() + 2) {
            assembler.chunk(&piece);
        }
        assert!(assembler.encoded.is_empty());
        assembler.end(end_of(b""));
        assert!(assembler.build(1).unwrap_err().contains("cap"));
    }

    #[test]
    fn spec_ckpt_5_past_the_total_cap_patches_are_emptied() {
        let one = |seq: i32| NewCheckpoint {
            seq,
            tool: "Edit".into(),
            files: Vec::new(),
            insertions: 1,
            deletions: 0,
            patch: "p".repeat(PATCH_MAX_BYTES),
            truncated: false,
            sha256: String::new(),
        };
        let mut all: Vec<NewCheckpoint> = (1..=20).map(one).collect();
        cap_total(&mut all);
        let kept = all.iter().filter(|c| !c.truncated).count();
        assert_eq!(kept, TOTAL_MAX_BYTES / PATCH_MAX_BYTES);
        assert!(
            all[kept..]
                .iter()
                .all(|c| c.patch.is_empty() && c.truncated)
        );
        assert!(all[kept..].iter().all(|c| c.insertions == 1));
    }

    #[test]
    fn a_nul_byte_never_reaches_the_store() {
        let built = sent(b"a\0b", 8).build(1).unwrap();
        assert_eq!(built.patch, "ab");
    }
}

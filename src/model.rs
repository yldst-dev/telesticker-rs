use std::path::PathBuf;

use serde::Serialize;

pub const DEFAULT_EMOJI: &str = "⭐";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StickerFormat {
    Static,
    Animated,
    Video,
}

impl StickerFormat {
    pub fn as_str(&self) -> &'static str {
        match self {
            StickerFormat::Static => "static",
            StickerFormat::Animated => "animated",
            StickerFormat::Video => "video",
        }
    }

    pub fn from_ext(ext: &str) -> Option<Self> {
        match ext {
            "png" | "webp" => Some(StickerFormat::Static),
            "tgs" => Some(StickerFormat::Animated),
            "webm" => Some(StickerFormat::Video),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub enum UploadStatus {
    Pending,
    Invalid(String),
    Uploading,
    Uploaded,
}

#[derive(Clone, Debug)]
pub struct StickerFile {
    pub path: PathBuf,
    pub size: u64,
    pub emoji_list: Vec<String>,
    pub status: UploadStatus,
}

#[derive(Clone, Debug, Serialize)]
pub struct InputSticker {
    pub sticker: String,
    pub format: String,
    pub emoji_list: Vec<String>,
}

#[derive(Clone)]
pub struct UploadConfig {
    pub token: String,
    pub owner_id: i64,
    pub bot_username: String,
    pub base_name: String,
    pub title: String,
    pub format: StickerFormat,
    pub files: Vec<(PathBuf, Vec<String>)>,
}

#[derive(Debug)]
pub enum WorkerMsg {
    Progress(usize, UploadStatus),
    Info(String),
    Done(anyhow::Result<()>),
    ScanDone(anyhow::Result<(StickerFormat, Vec<StickerFile>, Vec<String>)>),
}

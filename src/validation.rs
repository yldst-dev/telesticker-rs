use std::{fs, path::{Path, PathBuf}, process::Command};

use anyhow::{anyhow, Result};
use image::{imageops::FilterType, GenericImageView, ImageFormat};
use std::io::Cursor;
use serde::Deserialize;
use walkdir::WalkDir;

use crate::model::{StickerFile, StickerFormat, UploadStatus, DEFAULT_EMOJI};

pub fn scan_paths(paths: &[PathBuf], adjustments: &mut Vec<String>) -> Result<(StickerFormat, Vec<StickerFile>)> {
    if paths.is_empty() {
        return Err(anyhow!("파일이 없습니다"));
    }
    let mut fmt: Option<StickerFormat> = None;
    let mut files = Vec::new();

    for path in paths {
        if path.is_dir() {
            for entry in WalkDir::new(path).min_depth(1).max_depth(1) {
                let entry = entry?;
                if entry.file_type().is_file() {
                    add_file(entry.path(), &mut fmt, &mut files, adjustments)?;
                }
            }
        } else if path.is_file() {
            add_file(path, &mut fmt, &mut files, adjustments)?;
        }
    }

    let fmt = fmt.ok_or_else(|| anyhow!("지원 포맷 파일이 없습니다"))?;
    if files.is_empty() {
        return Err(anyhow!("파일이 없습니다"));
    }
    if files.len() > 120 {
        return Err(anyhow!("120개를 초과했습니다"));
    }
    Ok((fmt, files))
}

fn add_file(path: &Path, fmt: &mut Option<StickerFormat>, files: &mut Vec<StickerFile>, adjustments: &mut Vec<String>) -> Result<()> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_lowercase())
        .unwrap_or_default();
    let detected = match StickerFormat::from_ext(&ext) {
        Some(f) => f,
        None => return Ok(()),
    };
    if let Some(prev) = *fmt {
        if prev != detected {
            return Err(anyhow!("모든 파일 포맷이 같아야 합니다"));
        }
    } else {
        *fmt = Some(detected);
    }
    if detected == StickerFormat::Static {
        if let Some(msg) = fix_static_dimensions(path)? {
            adjustments.push(msg);
        }
    }

    let meta = fs::metadata(path)?;
    let size = meta.len();
    let status = match detected {
        StickerFormat::Static if size > 512 * 1024 => UploadStatus::Invalid("512KB 초과".into()),
        StickerFormat::Animated if size > 512 * 1024 => UploadStatus::Invalid("512KB 초과".into()),
        StickerFormat::Video if size > 256 * 1024 => UploadStatus::Invalid("256KB 초과".into()),
        StickerFormat::Video => match validate_video(path) {
            VideoValidation::Ok | VideoValidation::Skipped => UploadStatus::Pending,
            VideoValidation::Fail(msg) => UploadStatus::Invalid(msg),
        },
        _ => UploadStatus::Pending,
    };
    files.push(StickerFile {
        path: path.to_path_buf(),
        size,
        emoji_list: vec![DEFAULT_EMOJI.to_string()],
        status,
    });
    Ok(())
}

fn fix_static_dimensions(path: &Path) -> Result<Option<String>> {
    let format = match ImageFormat::from_path(path) {
        Ok(f) => f,
        Err(_) => return Ok(None),
    };
    if format != ImageFormat::Png && format != ImageFormat::WebP && format != ImageFormat::Jpeg {
        return Ok(None);
    }
    let mut img = image::open(path)?;
    let (w, h) = img.dimensions();
    if h == 512 && w <= 512 && (w == 512 || h == 512) {
        return Ok(None);
    }
    // resize height to 512 preserving aspect
    let new_w = ((w as f32 * 512.0) / h as f32).round().max(1.0) as u32;
    img = img.resize_exact(new_w, 512, FilterType::Lanczos3);
    let (rw, rh) = img.dimensions();
    let resized = if rw > 512 {
        let start_x = (rw - 512) / 2;
        img.crop_imm(start_x, 0, 512, rh)
    } else {
        img
    };

    let mut buf = Cursor::new(Vec::new());
    let save_fmt = match format {
        ImageFormat::WebP => ImageFormat::WebP,
        ImageFormat::Png | ImageFormat::Jpeg => ImageFormat::Png, // png로 재저장 (투명 유지)
        _ => ImageFormat::Png,
    };
    resized.write_to(&mut buf, save_fmt)?;
    fs::write(path, buf.into_inner())?;
    Ok(Some(format!(
        "크기 보정: {} ({}x{} -> {}x512{})",
        path.display(),
        w,
        h,
        resized.dimensions().0,
        if resized.dimensions().0 > 512 { " 자름" } else { "" }
    )))
}

#[derive(Debug)]
enum VideoValidation {
    Ok,
    Skipped,
    Fail(String),
}

#[derive(Deserialize)]
struct FfprobeStreams {
    streams: Vec<FfprobeStream>,
}

#[derive(Deserialize)]
struct FfprobeStream {
    width: Option<u32>,
    height: Option<u32>,
    duration: Option<String>,
    avg_frame_rate: Option<String>,
}

fn validate_video(path: &Path) -> VideoValidation {
    let output = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height,duration,avg_frame_rate",
            "-of",
            "json",
        ])
        .arg(path)
        .output();

    let output = match output {
        Ok(o) => o,
        Err(_) => return VideoValidation::Skipped,
    };
    if !output.status.success() {
        return VideoValidation::Skipped;
    }
    let parsed: FfprobeStreams = match serde_json::from_slice(&output.stdout) {
        Ok(p) => p,
        Err(_) => return VideoValidation::Skipped,
    };
    let stream = match parsed.streams.get(0) {
        Some(s) => s,
        None => return VideoValidation::Skipped,
    };
    if let (Some(w), Some(h)) = (stream.width, stream.height) {
        if w > 512 || h > 512 {
            return VideoValidation::Fail("해상도 512px 초과".into());
        }
    }
    if let Some(dur) = &stream.duration {
        if let Ok(sec) = dur.parse::<f64>() {
            if sec > 3.05 {
                return VideoValidation::Fail("길이 3초 초과".into());
            }
        }
    }
    if let Some(rate) = &stream.avg_frame_rate {
        let fps = parse_fps(rate);
        if fps > 30.0 + 1e-3 {
            return VideoValidation::Fail("30fps 초과".into());
        }
    }
    VideoValidation::Ok
}

fn parse_fps(rate: &str) -> f64 {
    if let Some((n, d)) = rate.split_once('/') {
        if let (Ok(n), Ok(d)) = (n.parse::<f64>(), d.parse::<f64>()) {
            if d.abs() > f64::EPSILON {
                return n / d;
            }
        }
    }
    rate.parse::<f64>().unwrap_or(0.0)
}

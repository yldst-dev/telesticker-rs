use std::path::Path;

use anyhow::{anyhow, Result};
use reqwest::multipart;
use serde::Deserialize;
use tokio::fs;

use crate::model::{InputSticker, StickerFormat};

#[derive(Debug, Deserialize)]
struct ApiResponse<T> {
    ok: bool,
    description: Option<String>,
    result: Option<T>,
}

#[derive(Debug, Deserialize)]
struct FileObj {
    file_id: String,
}

#[derive(Debug, Deserialize)]
struct UserObj {
    username: Option<String>,
}

#[derive(Clone)]
pub struct TelegramClient {
    token: String,
    http: reqwest::Client,
}

impl TelegramClient {
    pub fn new(token: String) -> Self {
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(20))
            .build()
            .expect("client build");
        Self { token, http }
    }

    fn url(&self, method: &str) -> String {
        format!("https://api.telegram.org/bot{}/{}", self.token, method)
    }

    pub async fn get_me(&self) -> Result<String> {
        let res: ApiResponse<UserObj> = self
            .http
            .get(self.url("getMe"))
            .send()
            .await?
            .json()
            .await?;
        if res.ok {
            res.result
                .and_then(|u| u.username)
                .ok_or_else(|| anyhow!("bot username 없음"))
        } else {
            Err(anyhow!(res.description.unwrap_or_else(|| "getMe 실패".into())))
        }
    }

    pub async fn upload_sticker_file(&self, owner: i64, path: &Path, format: StickerFormat) -> Result<String> {
        let bytes = fs::read(path).await?;
        let fname = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("sticker");
        let part = multipart::Part::bytes(bytes).file_name(fname.to_string());
        let form = multipart::Form::new()
            .text("user_id", owner.to_string())
            .text("sticker_format", format.as_str().to_string())
            .part("sticker", part);
        let res: ApiResponse<FileObj> = self
            .http
            .post(self.url("uploadStickerFile"))
            .multipart(form)
            .send()
            .await?
            .json()
            .await?;
        if res.ok {
            res.result
                .map(|f| f.file_id)
                .ok_or_else(|| anyhow!("file_id 없음"))
        } else {
            Err(anyhow!(res.description.unwrap_or_else(|| "upload 실패".into())))
        }
    }

    pub async fn create_new_sticker_set(
        &self,
        owner: i64,
        name: &str,
        title: &str,
        stickers: &[InputSticker],
    ) -> Result<()> {
        let form = multipart::Form::new()
            .text("user_id", owner.to_string())
            .text("name", name.to_string())
            .text("title", title.to_string())
            .text("sticker_type", "regular".to_string())
            .text("stickers", serde_json::to_string(stickers)?);
        let res: ApiResponse<bool> = self
            .http
            .post(self.url("createNewStickerSet"))
            .multipart(form)
            .send()
            .await?
            .json()
            .await?;
        if res.ok {
            Ok(())
        } else {
            Err(anyhow!(res.description.unwrap_or_else(|| "createNewStickerSet 실패".into())))
        }
    }

    pub async fn add_sticker_to_set(&self, owner: i64, name: &str, sticker: &InputSticker) -> Result<()> {
        let form = multipart::Form::new()
            .text("user_id", owner.to_string())
            .text("name", name.to_string())
            .text("sticker", serde_json::to_string(sticker)?);
        let res: ApiResponse<bool> = self
            .http
            .post(self.url("addStickerToSet"))
            .multipart(form)
            .send()
            .await?
            .json()
            .await?;
        if res.ok {
            Ok(())
        } else {
            Err(anyhow!(res.description.unwrap_or_else(|| "addStickerToSet 실패".into())))
        }
    }
}

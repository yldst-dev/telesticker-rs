use std::path::PathBuf;

use anyhow::{anyhow, Context, Result};
use crossterm::{event::{Event as CEvent, EventStream, KeyCode, KeyEvent, KeyModifiers, MouseEventKind}, execute, terminal::{disable_raw_mode, enable_raw_mode, Clear, ClearType}};
use futures::StreamExt;
use ratatui::{backend::CrosstermBackend, Terminal};
use tokio::{sync::mpsc, time};
use tokio_stream::wrappers::IntervalStream;

use crate::{model::{StickerFile, StickerFormat, UploadConfig, UploadStatus, WorkerMsg}, telegram::TelegramClient, ui::build_ui, validation::scan_paths};
use std::fs;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputTarget {
    Token,
    OwnerId,
    BaseName,
    Title,
    Directory,
    Emoji,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Normal,
    Editing(InputTarget),
}

pub struct AppViewState {
    pub token: Option<String>,
    pub owner_id: Option<i64>,
    pub bot_username: Option<String>,
    pub base_name: String,
    pub title: String,
    pub directory: Option<PathBuf>,
    pub format: Option<StickerFormat>,
    pub files: Vec<StickerFile>,
    pub selected: usize,
    pub mode: Mode,
    pub input_buffer: String,
    pub message: String,
    pub uploading: bool,
    pub logs: Vec<String>,
    pub show_logs: bool,
    pub scanning: bool,
    pub log_scroll: usize,
}

impl Default for AppViewState {
    fn default() -> Self {
        Self {
            token: std::env::var("TELEGRAM_BOT_TOKEN").ok(),
            owner_id: std::env::var("TELEGRAM_OWNER_ID").ok().and_then(|v| v.parse().ok()),
            bot_username: None,
            base_name: String::new(),
            title: String::new(),
            directory: None,
            format: None,
            files: Vec::new(),
            selected: 0,
            mode: Mode::Normal,
            input_buffer: String::new(),
            message: String::from("d: 폴더 선택 → u: 업로드"),
            uploading: false,
            logs: Vec::new(),
            show_logs: true,
            scanning: false,
            log_scroll: 0,
        }
    }
}

pub struct App {
    state: AppViewState,
    worker_tx: mpsc::UnboundedSender<WorkerMsg>,
    worker_rx: mpsc::UnboundedReceiver<WorkerMsg>,
}

impl App {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        Self {
            state: AppViewState::default(),
            worker_tx: tx,
            worker_rx: rx,
        }
    }

    pub async fn run(&mut self) -> Result<()> {
        enable_raw_mode()?;
        let mut stdout = std::io::stdout();
        execute!(stdout, crossterm::terminal::EnterAlternateScreen, Clear(ClearType::All))?;
        let backend = CrosstermBackend::new(stdout);
        let mut terminal = Terminal::new(backend)?;

        // 초기 getMe 자동 호출 (토큰+owner_id가 이미 채워져 있고 bot_username 비어 있을 때)
        if self.state.token.is_some() && self.state.owner_id.is_some() && self.state.bot_username.is_none() {
            if let Some(token) = &self.state.token {
                let client = TelegramClient::new(token.clone());
                match client.get_me().await {
                    Ok(name) => {
                        self.state.bot_username = Some(name.clone());
                        self.state.message = format!("봇 username: {}", name);
                    }
                    Err(e) => self.state.message = format!("자동 getMe 실패: {}", e),
                }
            }
        }

        let mut reader = EventStream::new();
        let tick = IntervalStream::new(time::interval(std::time::Duration::from_millis(200)));
        tokio::pin!(tick);

        loop {
            terminal.draw(|f| build_ui(&self.state, f))?;

            tokio::select! {
                maybe_evt = reader.next() => {
                    if let Some(Ok(evt)) = maybe_evt {
                        match evt {
                            CEvent::Key(key) => {
                                if let Mode::Editing(target) = self.state.mode {
                                    handle_input_mode(key, target, &mut self.state, self.worker_tx.clone())?;
                                } else if handle_normal_mode(key, &mut self.state, self.worker_tx.clone()).await? {
                                    break;
                                }
                            }
                            CEvent::Mouse(m) => handle_mouse(m, &mut self.state),
                            _ => {}
                        }
                    }
                }
                Some(msg) = self.worker_rx.recv() => {
                    handle_worker_msg(&mut self.state, msg);
                }
                _ = tick.next() => {}
            }
        }

        disable_raw_mode()?;
        execute!(terminal.backend_mut(), crossterm::terminal::LeaveAlternateScreen)?;
        terminal.show_cursor()?;
        Ok(())
    }
}

fn handle_worker_msg(state: &mut AppViewState, msg: WorkerMsg) {
    match msg {
        WorkerMsg::Progress(idx, status) => {
            if let Some(file) = state.files.get_mut(idx) {
                file.status = status;
            }
        }
        WorkerMsg::Info(s) => {
            state.message = s;
            push_log(state, state.message.clone());
        }
        WorkerMsg::Done(result) => {
            state.uploading = false;
            match result {
                Ok(_) => state.message = "업로드 완료".into(),
                Err(e) => state.message = format!("업로드 실패: {}", e),
            }
            push_log(state, state.message.clone());
        }
        WorkerMsg::ScanDone(result) => {
            state.scanning = false;
            match result {
                Ok((fmt, files, adjustments)) => {
                    if let Err(e) = merge_files(state, fmt, files, adjustments) {
                        state.message = format!("병합 실패: {}", e);
                    }
                }
                Err(e) => state.message = format!("스캔 실패: {}", e),
            }
        }
    }
}

fn handle_input_mode(key: KeyEvent, target: InputTarget, state: &mut AppViewState, tx: mpsc::UnboundedSender<WorkerMsg>) -> Result<()> {
    match key.code {
        KeyCode::Esc => {
            state.mode = Mode::Normal;
            state.input_buffer.clear();
        }
        KeyCode::Enter => {
            if let Err(e) = finish_input(target, state, tx) {
                state.message = format!("입력 오류: {}", e);
            }
        }
        KeyCode::Backspace => {
            state.input_buffer.pop();
        }
        KeyCode::Char(c) => {
            state.input_buffer.push(c);
        }
        _ => {}
    }
    Ok(())
}

fn finish_input(target: InputTarget, state: &mut AppViewState, tx: mpsc::UnboundedSender<WorkerMsg>) -> Result<()> {
    let val = state.input_buffer.trim();
    match target {
        InputTarget::Token => {
            if val.is_empty() {
                return Err(anyhow!("토큰이 비어있습니다"));
            }
            state.token = Some(val.to_string());
            std::fs::write(".env", format!("TELEGRAM_BOT_TOKEN={}\n", val)).context(".env 저장 실패")?;
            persist_env("TELEGRAM_BOT_TOKEN", val)?;
            state.message = "토큰 저장 완료".into();
        }
        InputTarget::OwnerId => {
            if val.starts_with('@') {
                return Err(anyhow!("소유자 ID는 숫자입니다. 예: 123456789"));
            }
            let id: i64 = val.parse().context("owner id 숫자 아님")?;
            state.owner_id = Some(id);
            persist_env("TELEGRAM_OWNER_ID", &id.to_string())?;
            state.message = format!("소유자 ID 설정: {}", id);
        }
        InputTarget::BaseName => {
            state.base_name = val.to_string();
            state.message = format!("베이스명: {}", state.base_name);
        }
        InputTarget::Title => {
            state.title = val.to_string();
            state.message = format!("제목: {}", state.title);
        }
        InputTarget::Directory => {
            let path = PathBuf::from(val);
            start_scan(state, vec![path], tx);
        }
        InputTarget::Emoji => {
            if state.files.is_empty() {
                return Err(anyhow!("파일이 없습니다"));
            }
            let list: Vec<String> = state
                .input_buffer
                .split_whitespace()
                .map(|s| s.to_string())
                .collect();
            if list.is_empty() {
                return Err(anyhow!("이모지를 입력하세요"));
            }
            if let Some(file) = state.files.get_mut(state.selected) {
                file.emoji_list = list;
            }
            state.message = "이모지 설정 완료".into();
        }
    }
    state.mode = Mode::Normal;
    state.input_buffer.clear();
    Ok(())
}

fn directory_message(count: usize, fmt: &str) -> String {
    if count >= 120 {
        format!("{}개 파일(최대 120) | 포맷 {} | 최초 50개로 세트 생성 후 추가 업로드", count, fmt)
    } else {
        format!("{}개 파일, 포맷: {}", count, fmt)
    }
}

fn merge_files(state: &mut AppViewState, fmt: StickerFormat, mut new_files: Vec<StickerFile>, adjustments: Vec<String>) -> Result<()> {
    if let Some(cur_fmt) = state.format {
        if cur_fmt != fmt {
            return Err(anyhow!("이미 선택된 포맷과 다릅니다"));
        }
    } else {
        state.format = Some(fmt);
    }

    let total = state.files.len() + new_files.len();
    if total > 120 {
        return Err(anyhow!("총 파일이 120개를 초과합니다"));
    }
    state.files.extend(new_files.drain(..));
    for a in adjustments {
        push_log(state, a);
    }
    state.message = directory_message(state.files.len(), fmt.as_str());
    Ok(())
}

async fn handle_normal_mode(key: KeyEvent, state: &mut AppViewState, tx: mpsc::UnboundedSender<WorkerMsg>) -> Result<bool> {
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
        return Ok(true);
    }
    match key.code {
        KeyCode::Char('q') => return Ok(true),
        KeyCode::Char('t') => start_input(state, InputTarget::Token),
        KeyCode::Char('i') => start_input(state, InputTarget::OwnerId),
        KeyCode::Char('b') => start_input(state, InputTarget::BaseName),
        KeyCode::Char('n') => start_input(state, InputTarget::Title),
        KeyCode::Char('d') => start_input(state, InputTarget::Directory),
        KeyCode::Char('o') => {
            let picked = tokio::task::block_in_place(|| rfd::FileDialog::new().pick_folder());
            if let Some(path) = picked {
                start_scan(state, vec![path], tx.clone());
            } else {
                state.message = "폴더 선택 취소".into();
            }
        }
        KeyCode::Char('p') => {
            let picked = tokio::task::block_in_place(|| rfd::FileDialog::new().pick_files());
            if let Some(paths) = picked {
                start_scan(state, paths, tx.clone());
            } else {
                state.message = "파일 선택 취소".into();
            }
        }
        KeyCode::Char('e') => {
            if state.files.is_empty() {
                state.message = "파일을 먼저 불러오세요".into();
            } else {
                start_input(state, InputTarget::Emoji);
                state.input_buffer = state.files[state.selected].emoji_list.join(" ");
            }
        }
        KeyCode::Up => {
            if state.selected > 0 {
                state.selected -= 1;
            }
        }
        KeyCode::Down => {
            if state.selected + 1 < state.files.len() {
                state.selected += 1;
            }
        }
        KeyCode::Char('k') => {
            // 로그 위로 스크롤 (과거)
            if state.show_logs {
                state.log_scroll = state.log_scroll.saturating_add(3);
            }
        }
        KeyCode::Char('j') => {
            // 로그 아래로 스크롤 (최근)
            if state.show_logs {
                state.log_scroll = state.log_scroll.saturating_sub(3);
            }
        }
        KeyCode::Char('g') => {
            if let Some(token) = &state.token {
                let client = TelegramClient::new(token.clone());
                match client.get_me().await {
                    Ok(name) => {
                        state.bot_username = Some(name.clone());
                        state.message = format!("봇 username: {}", name);
                    }
                    Err(e) => state.message = format!("getMe 실패: {}", e),
                }
            } else {
                state.message = "토큰을 먼저 입력하세요".into();
            }
        }
        KeyCode::Char('u') => {
            if state.uploading {
                state.message = "이미 업로드 중".into();
                return Ok(false);
            }
            let cfg = match build_config(state) {
                Ok(c) => c,
                Err(e) => {
                    state.message = format!("업로드 불가: {}", e);
                    return Ok(false);
                }
            };
            for file in state.files.iter_mut() {
                if matches!(file.status, UploadStatus::Invalid(_)) {
                    state.message = "유효하지 않은 파일이 있습니다".into();
                    return Ok(false);
                }
                file.status = UploadStatus::Uploading;
            }
            state.uploading = true;
            state.message = "업로드 시작".into();
            let worker_tx = tx.clone();
            tokio::spawn(run_upload(cfg, worker_tx));
        }
        KeyCode::Char('l') => {
            state.show_logs = !state.show_logs;
            state.message = if state.show_logs { "로그 표시".into() } else { "로그 숨김".into() };
        }
        _ => {}
    }
    Ok(false)
}

fn persist_env(key: &str, val: &str) -> Result<()> {
    // 간단히 .env를 덮어쓰지 않고 append/replace 로직: 기존 파일 읽어 키만 교체, 없으면 추가
    let path = ".env";
    let mut map = std::collections::BTreeMap::new();
    if let Ok(content) = fs::read_to_string(path) {
        for line in content.lines() {
            if let Some((k, v)) = line.split_once('=') {
                map.insert(k.to_string(), v.to_string());
            }
        }
    }
    map.insert(key.to_string(), val.to_string());
    let mut out = String::new();
    for (k, v) in map {
        out.push_str(&format!("{}={}\n", k, v));
    }
    fs::write(path, out).context(".env 저장 실패")?;
    Ok(())
}

fn push_log(state: &mut AppViewState, line: String) {
    state.logs.push(line);
    if state.logs.len() > 200 {
        let overflow = state.logs.len() - 200;
        state.logs.drain(0..overflow);
    }
    state.log_scroll = 0; // 새 로그가 오면 뷰를 최신으로
}

fn handle_mouse(event: crossterm::event::MouseEvent, state: &mut AppViewState) {
    match event.kind {
        MouseEventKind::ScrollUp => {
            if state.show_logs {
                state.log_scroll = state.log_scroll.saturating_add(3);
            }
        }
        MouseEventKind::ScrollDown => {
            if state.show_logs {
                state.log_scroll = state.log_scroll.saturating_sub(3);
            }
        }
        _ => {}
    }
}

fn start_input(state: &mut AppViewState, target: InputTarget) {
    state.mode = Mode::Editing(target);
    state.input_buffer.clear();
}

fn build_config(state: &AppViewState) -> Result<UploadConfig> {
    let token = state.token.clone().ok_or_else(|| anyhow!("토큰 필요"))?;
    let owner_id = state.owner_id.ok_or_else(|| anyhow!("소유자 ID 필요"))?;
    let format = state.format.ok_or_else(|| anyhow!("포맷 미확인"))?;
    let bot_username = state
        .bot_username
        .clone()
        .ok_or_else(|| anyhow!("먼저 g 키로 봇 username을 불러오세요"))?;
    let base_name = state.base_name.trim();
    if base_name.is_empty() {
        return Err(anyhow!("베이스 이름이 비었습니다"));
    }
    let title = state.title.trim();
    if title.is_empty() {
        return Err(anyhow!("제목이 비었습니다"));
    }
    let files: Vec<(PathBuf, Vec<String>)> = state
        .files
        .iter()
        .map(|f| (f.path.clone(), f.emoji_list.clone()))
        .collect();
    Ok(UploadConfig {
        token,
        owner_id,
        bot_username,
        base_name: base_name.to_string(),
        title: title.to_string(),
        format,
        files,
    })
}

async fn run_upload(cfg: UploadConfig, tx: mpsc::UnboundedSender<WorkerMsg>) {
    let client = TelegramClient::new(cfg.token.clone());
    let name = format!("{}_by_{}", cfg.base_name, cfg.bot_username);

    let notify = |msg: String, tx: &mpsc::UnboundedSender<WorkerMsg>| {
        let _ = tx.send(WorkerMsg::Info(msg));
    };

    let res: Result<()> = async {
        if cfg.files.is_empty() {
            return Err(anyhow!("파일이 없습니다"));
        }

        let initial_count = cfg.files.len().min(50);
        if cfg.files.len() > 50 {
            notify("50개로 세트 생성 후 나머지 추가 업로드".into(), &tx);
        }

        let mut initial_stickers = Vec::with_capacity(initial_count);
        for (idx, (path, emojis)) in cfg.files.iter().take(initial_count).enumerate() {
            notify(format!("upload {}/{} (세트 생성용)", idx + 1, initial_count), &tx);
            let fid = client
                .upload_sticker_file(cfg.owner_id, path, cfg.format)
                .await?;
            initial_stickers.push(crate::model::InputSticker {
                sticker: fid,
                format: cfg.format.as_str().to_string(),
                emoji_list: emojis.clone(),
            });
        }

        client
            .create_new_sticker_set(cfg.owner_id, &name, &cfg.title, &initial_stickers)
            .await?;
        for idx in 0..initial_count {
            let _ = tx.send(WorkerMsg::Progress(idx, UploadStatus::Uploaded));
        }

        for (idx, (path, emojis)) in cfg.files.iter().enumerate().skip(initial_count) {
            notify(
                format!(
                    "upload {}/{} (세트 추가)",
                    idx + 1,
                    cfg.files.len()
                ),
                &tx,
            );
            let fid = client
                .upload_sticker_file(cfg.owner_id, path, cfg.format)
                .await?;
            let sticker = crate::model::InputSticker {
                sticker: fid,
                format: cfg.format.as_str().to_string(),
                emoji_list: emojis.clone(),
            };
            client
                .add_sticker_to_set(cfg.owner_id, &name, &sticker)
                .await?;
            let _ = tx.send(WorkerMsg::Progress(idx, UploadStatus::Uploaded));
        }
        Ok(())
    }
    .await;

    let _ = tx.send(WorkerMsg::Done(res));
}

fn start_scan(state: &mut AppViewState, paths: Vec<PathBuf>, tx: mpsc::UnboundedSender<WorkerMsg>) {
    if state.scanning {
        state.message = "이미 스캔 중입니다".into();
        return;
    }
    state.scanning = true;
    state.message = "스캔 시작".into();
    let paths_clone = paths.clone();
    tokio::spawn(async move {
        let res = tokio::task::spawn_blocking(move || {
            let mut adjustments = Vec::new();
            scan_paths(&paths_clone, &mut adjustments).map(|(fmt, files)| (fmt, files, adjustments))
        })
        .await
        .unwrap_or_else(|e| Err(anyhow!(e.to_string())));
        let _ = tx.send(WorkerMsg::ScanDone(res));
    });
}

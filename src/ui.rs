use ratatui::{
    layout::{Constraint, Direction, Layout},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, Paragraph, Wrap, Gauge},
    Frame,
};

use crate::app::{AppViewState, InputTarget, Mode};
use crate::model::UploadStatus;

pub fn build_ui(app: &AppViewState, f: &mut Frame<'_>) {
    let missing = collect_missing(app);
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .margin(1)
        .constraints([
            Constraint::Length(3),  // info
            Constraint::Length(5),  // tips
            Constraint::Min(5),     // file list
            Constraint::Length(4),  // footer (commands) — 높여서 줄바꿈 여유
            Constraint::Length(3),  // input line
        ]
        .as_ref())
        .split(f.area());

    let info = vec![
        Line::from(vec![
            field_span("토큰", display_opt(&app.token), app.token.is_none()),
            Span::raw(" | "),
            field_span(
                "소유자",
                display_opt(&app.owner_id.as_ref().map(|i| i.to_string())),
                app.owner_id.is_none(),
            ),
            Span::raw(" | "),
            field_span(
                "봇",
                display_opt(&app.bot_username),
                app.bot_username.is_none(),
            ),
        ]),
        Line::from(vec![
            field_span("베이스네임", app.base_name.clone(), app.base_name.trim().is_empty()),
            Span::raw(" | "),
            field_span("제목", app.title.clone(), app.title.trim().is_empty()),
            Span::raw(" | 폴더: "),
            field_span(
                "",
                app.directory
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "(미선택)".into()),
                app.directory.is_none(),
            ),
            Span::raw(" | 포맷: "),
            field_span(
                "",
                app.format
                    .map(|f| f.as_str().to_string())
                    .unwrap_or_else(|| "-".into()),
                app.format.is_none(),
            ),
        ]),
    ];
    let info_paragraph = Paragraph::new(info)
        .block(Block::default().borders(Borders::ALL).title("상태"))
        .wrap(Wrap { trim: true });
    f.render_widget(info_paragraph, chunks[0]);

    let tip_area = chunks[1];
    let list_area = chunks[2];
    let height = list_area.height.saturating_sub(2) as usize; // minus borders
    let total = app.files.len();
    let start = if total > height && app.selected >= height {
        app.selected + 1 - height
    } else {
        0
    };
    let end = std::cmp::min(start + height, total);

    let list_width = list_area.width.saturating_sub(4) as usize; // base width before log split
    let files: Vec<ListItem> = app
        .files
        .iter()
        .enumerate()
        .skip(start)
        .take(end - start)
        .map(|(i, file)| {
            let status_text = match &file.status {
                UploadStatus::Pending => "pending".to_string(),
                UploadStatus::Invalid(e) => format!("invalid: {}", e),
                UploadStatus::Uploading => "uploading".into(),
                UploadStatus::Uploaded => "done".into(),
            };
            let base = format!(
                "{:3}. {} ({} KB) [{}] emoji: {}",
                i + 1,
                truncate_middle(&file.path.display().to_string(), list_width.saturating_sub(20)),
                file.size / 1024,
                status_text,
                file.emoji_list.join(" ")
            );
            let mut item = ListItem::new(base);
            if i == app.selected {
                item = item.style(Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD));
            }
            item
        })
        .collect();

    let main_chunks: Vec<ratatui::prelude::Rect> = if app.show_logs {
        Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(60), Constraint::Percentage(40)])
            .split(list_area)
            .to_vec()
    } else {
        vec![list_area]
    };

    // file column split into list + count bar
    let file_col_chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(3), Constraint::Length(1)])
        .split(main_chunks[0]);

    let list_widget = List::new(files)
        .block(Block::default().borders(Borders::ALL).title("파일"));
    f.render_widget(list_widget, file_col_chunks[0]);

    let count_bar = Paragraph::new(format!(" 총 {} 개", app.files.len()))
        .style(Style::default().bg(Color::Blue).fg(Color::White))
        .alignment(ratatui::layout::Alignment::Center)
        .block(Block::default().borders(Borders::NONE));
    f.render_widget(count_bar, file_col_chunks[1]);

    if app.show_logs {
        let max_lines = main_chunks[1].height.saturating_sub(2) as usize;
        let effective_scroll = std::cmp::min(app.log_scroll, app.logs.len());
        let end = app.logs.len().saturating_sub(effective_scroll);
        let start = end.saturating_sub(max_lines);
        let text = app.logs
            .iter()
            .enumerate()
            .filter(|(idx, _)| *idx >= start && *idx < end)
            .map(|(_, l)| l.clone())
            .collect::<Vec<_>>()
            .join("\n");
        let log_block = Paragraph::new(text)
            .wrap(Wrap { trim: false })
            .block(Block::default().borders(Borders::ALL).title("로그(l)"));
        f.render_widget(log_block, main_chunks[1]);
    }

    let tip_lines: Vec<Line> = missing
        .iter()
        .map(|m| Line::from(Span::styled(format!("• {}", m), Style::default().fg(Color::LightRed))))
        .collect();

    let blue = Style::default().fg(Color::Blue);
    let mut help_lines = Vec::new();
    help_lines.push(Line::from(vec![Span::styled(
        "• 명령: t 토큰 | i 소유자ID | b 베이스명 | n 제목 | d 경로입력 | o 폴더 | p 파일 | g getMe | e 이모지 | u 업로드 | l 로그토글 | q 종료",
        blue,
    )]));
    help_lines.push(Line::from(vec![Span::styled("• 파일 이동: ↑/↓   • 로그 스크롤: j/k", blue)]));
    help_lines.push(Line::from(vec![Span::raw(format!("{}", app.message))]));

    let footer = Paragraph::new(help_lines)
        .block(Block::default().borders(Borders::ALL).title("명령"))
        .wrap(Wrap { trim: true });
    f.render_widget(footer, chunks[3]);

    // Missing tips separate box to avoid overlap with input area
    let progress_line = if app.uploading && !app.files.is_empty() {
        let total = app.files.len() as f64;
        let uploaded = app
            .files
            .iter()
            .filter(|f| matches!(f.status, UploadStatus::Uploaded))
            .count() as f64;
        let ratio = (uploaded / total).clamp(0.0, 1.0);
        Some(Gauge::default()
            .block(Block::default().borders(Borders::ALL).title("업로드 진행"))
            .gauge_style(Style::default().fg(Color::LightGreen).bg(Color::Black))
            .ratio(ratio)
            .label(format!("{}/{}", uploaded as usize, total as usize)))
    } else {
        None
    };

    if !missing.is_empty() {
        let tip_block = Paragraph::new(tip_lines)
            .wrap(Wrap { trim: true })
            .block(Block::default().borders(Borders::ALL).title("미입력/안내"));
        f.render_widget(tip_block, tip_area);
    }
    if let Some(g) = progress_line {
        let gauge_area = if missing.is_empty() {
            tip_area
        } else {
            Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
                .split(tip_area)[1]
        };
        f.render_widget(g, gauge_area);
    }

    if let Mode::Editing(target) = app.mode {
        let title = match target {
            InputTarget::Emoji => "이모지 입력 (공백 구분)",
            InputTarget::Token => "토큰 입력",
            InputTarget::OwnerId => "소유자 ID 입력",
            InputTarget::BaseName => "베이스명 입력",
            InputTarget::Title => "제목 입력",
            InputTarget::Directory => "경로 입력",
        };
        let prompt = Paragraph::new(app.input_buffer.clone())
            .style(Style::default().fg(Color::Yellow))
            .block(Block::default().borders(Borders::ALL).title(title));
        f.render_widget(prompt, chunks[4]);
    } else {
        let prompt = Paragraph::new("")
            .block(Block::default().borders(Borders::ALL).title("입력"));
        f.render_widget(prompt, chunks[4]);
    }
}

fn display_opt<T: ToString>(opt: &Option<T>) -> String {
    opt.as_ref().map(|v| v.to_string()).unwrap_or_else(|| "(없음)".into())
}

fn truncate_middle(s: &str, max: usize) -> String {
    if max == 0 {
        return "".into();
    }
    let len = s.chars().count();
    if len <= max {
        return s.to_string();
    }
    if max <= 3 {
        return "..."[..max].to_string();
    }
    let keep = max - 3;
    let front = keep / 2;
    let back = keep - front;
    let prefix: String = s.chars().take(front).collect();
    let suffix: String = s.chars().rev().take(back).collect::<String>().chars().rev().collect();
    format!("{}...{}", prefix, suffix)
}

fn field_span(label: &str, value: String, missing: bool) -> Span<'static> {
    let mut text = String::new();
    if !label.is_empty() {
        text.push_str(label);
        text.push(':');
        text.push(' ');
    }
    text.push_str(&value);
    if missing {
        Span::styled(text, Style::default().fg(Color::Red))
    } else {
        Span::raw(text)
    }
}

fn collect_missing(app: &AppViewState) -> Vec<String> {
    let mut v = Vec::new();
    if app.token.is_none() {
        v.push("토큰: BotFather에서 발급 후 t 로 입력".to_string());
    }
    if app.owner_id.is_none() {
        v.push("소유자ID: @userinfobot 으로 확인 후 i 로 입력".to_string());
    }
    if app.bot_username.is_none() {
        v.push("봇 username: g 로 getMe".to_string());
    }
    if app.base_name.trim().is_empty() {
        v.push("베이스네임: b 로 입력 (pack_by_bot)".to_string());
    }
    if app.title.trim().is_empty() {
        v.push("제목: n 로 입력".to_string());
    }
    if app.directory.is_none() && app.files.is_empty() {
        v.push("파일/폴더: d 입력 또는 o/p 선택".to_string());
    }
    if app.format.is_none() {
        v.push("포맷: 파일 선택 시 자동 결정".to_string());
    }
    v
}

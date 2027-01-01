use crate::app::{App, FocusPane, InputMode, ListSource};
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap};
use ratatui::Frame;

pub fn draw_ui(frame: &mut Frame<'_>, app: &App) {
    let root_chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3), // Thanh tìm kiếm / cập nhật link (trên)
            Constraint::Min(10),   // Danh sách (trái) + Chi tiết & Tập (phải)
            Constraint::Length(3), // Thanh trạng thái (dưới)
        ])
        .split(frame.area());

    draw_top_bar(frame, app, root_chunks[0]);

    let body_chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(42), Constraint::Percentage(58)])
        .split(root_chunks[1]);

    draw_left_list(frame, app, body_chunks[0]);
    draw_right_detail(frame, app, body_chunks[1]);
    draw_status_bar(frame, app, root_chunks[2]);
}

fn draw_top_bar(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let (title, content, border_color) = match app.input_mode {
        InputMode::Search => (
            " Tìm kiếm Anime (Enter để tìm, Esc hủy) ",
            format!(" 🔍 {}█", app.search_input),
            Color::Yellow,
        ),
        InputMode::DomainUpdate => (
            " Cập nhật Link AnimeVietSub mới (Dán link bất kỳ rồi nhấn Enter, Esc hủy) ",
            format!(" 🌐 {}█", app.domain_input),
            Color::LightMagenta,
        ),
        InputMode::Normal => (
            "",
            if app.search_input.is_empty() {
                " Nhấn '/' để tìm anime, hoặc 'u' để dán link tên miền AnimeVietSub mới..."
                    .to_string()
            } else {
                format!(" Từ khóa hiện tại: {}", app.search_input)
            },
            Color::Cyan,
        ),
    };

    // Dùng chuỗi sở hữu an toàn (không leak bộ nhớ qua mỗi frame!)
    let block_title = match app.input_mode {
        InputMode::Normal => format!(
            " ani-rs TUI [BETA] │ Nguồn: {} │ [/] Tìm  [u] Dán link mới  [g] Home ",
            app.active_domain
        ),
        _ => title.to_string(),
    };

    let bar = Paragraph::new(content).block(
        Block::default()
            .title(block_title)
            .borders(Borders::ALL)
            .border_style(Style::default().fg(border_color)),
    );
    frame.render_widget(bar, area);
}

fn draw_left_list(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let is_focused = app.focus == FocusPane::List && app.input_mode == InputMode::Normal;
    let border_color = if is_focused {
        Color::LightCyan
    } else {
        Color::DarkGray
    };

    let header = match app.list_source {
        ListSource::Home => " Mới cập nhật (Home) ",
        ListSource::Search => " Kết quả tìm kiếm ",
        ListSource::Bookmarks => " Tủ phim (Bookmarks) ",
        ListSource::History => " Lịch sử đã xem ",
    };

    let items: Vec<ListItem<'_>> = if app.list_source == ListSource::History {
        app.history_items
            .iter()
            .map(|h| {
                let mins = h.position_sec / 60;
                let secs = h.position_sec % 60;
                ListItem::new(Line::from(vec![
                    Span::styled(&h.title, Style::default().fg(Color::White)),
                    Span::styled(
                        format!(" [Tập {} • {:02}:{:02}]", h.ep_name, mins, secs),
                        Style::default().fg(Color::LightYellow),
                    ),
                ]))
            })
            .collect()
    } else {
        app.items
            .iter()
            .map(|it| {
                let ep_badge = it
                    .latest_ep
                    .as_deref()
                    .map(|e| format!(" [{e}]"))
                    .unwrap_or_default();
                ListItem::new(Line::from(vec![
                    Span::styled(&it.title, Style::default().fg(Color::White)),
                    Span::styled(ep_badge, Style::default().fg(Color::LightGreen)),
                ]))
            })
            .collect()
    };

    let list_widget = List::new(items)
        .block(
            Block::default()
                .title(header)
                .borders(Borders::ALL)
                .border_style(Style::default().fg(border_color)),
        )
        .highlight_style(
            Style::default()
                .bg(Color::Rgb(45, 35, 90))
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▶ ");

    let mut state = ListState::default();
    if app.current_list_len() > 0 {
        state.select(Some(app.selected_list_idx));
    }
    frame.render_stateful_widget(list_widget, area, &mut state);
}

fn draw_right_detail(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let right_chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Percentage(48), Constraint::Percentage(52)])
        .split(area);

    let info_block = Block::default()
        .title(" Thông tin Anime ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::DarkGray));

    if let Some(ref detail) = app.current_detail {
        let mut lines = vec![Line::from(Span::styled(
            &detail.title,
            Style::default()
                .fg(Color::LightCyan)
                .add_modifier(Modifier::BOLD),
        ))];
        if let Some(ref alt) = detail.alt_title {
            lines.push(Line::from(Span::styled(
                alt,
                Style::default().fg(Color::Gray),
            )));
        }

        let meta = format!(
            "Năm: {} │ Đánh giá: {} │ Trạng thái: {}",
            detail
                .year
                .map(|y| y.to_string())
                .unwrap_or_else(|| "?".into()),
            detail
                .rating
                .map(|r| format!("{r:.1}★"))
                .unwrap_or_else(|| "?".into()),
            detail.status.as_deref().unwrap_or("Đang cập nhật")
        );
        lines.push(Line::from(Span::styled(
            meta,
            Style::default().fg(Color::LightYellow),
        )));

        if !detail.genres.is_empty() {
            lines.push(Line::from(Span::styled(
                format!("Thể loại: {}", detail.genres.join(", ")),
                Style::default().fg(Color::LightGreen),
            )));
        }

        if !app.available_servers.is_empty() {
            let srvs: Vec<String> = app
                .available_servers
                .iter()
                .map(|s| {
                    if s.is_active {
                        format!("[*{}]", s.name)
                    } else {
                        s.name.clone()
                    }
                })
                .collect();
            lines.push(Line::from(Span::styled(
                format!("Server (nhấn 's' đổi): {}", srvs.join("  ")),
                Style::default().fg(Color::LightMagenta),
            )));
        }

        lines.push(Line::from(""));
        lines.push(Line::from(detail.synopsis.as_str()));

        let info = Paragraph::new(lines)
            .block(info_block)
            .wrap(Wrap { trim: true });
        frame.render_widget(info, right_chunks[0]);

        // Danh sách tập phim bên dưới
        let ep_focused = app.focus == FocusPane::Episodes && app.input_mode == InputMode::Normal;
        let ep_border = if ep_focused {
            Color::LightCyan
        } else {
            Color::DarkGray
        };

        let ep_items: Vec<ListItem<'_>> = detail
            .episodes
            .iter()
            .map(|ep| ListItem::new(format!("🎬 Tập {} ({})", ep.name, ep.slug)))
            .collect();

        let ep_list = List::new(ep_items)
            .block(
                Block::default()
                    .title(format!(
                        " Danh sách tập ({} tập) — Nhấn Enter để xem ",
                        detail.episodes.len()
                    ))
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(ep_border)),
            )
            .highlight_style(
                Style::default()
                    .bg(Color::Rgb(30, 80, 60))
                    .fg(Color::White)
                    .add_modifier(Modifier::BOLD),
            )
            .highlight_symbol("▶ ");

        let mut ep_state = ListState::default();
        if !detail.episodes.is_empty() {
            ep_state.select(Some(app.selected_ep_idx));
        }
        frame.render_stateful_widget(ep_list, right_chunks[1], &mut ep_state);
    } else {
        let placeholder = Paragraph::new(
            "Chọn một bộ anime ở cột bên trái và nhấn [Enter] để xem chi tiết & danh sách tập.\n\n\
             Mẹo: Nếu tên miền AnimeVietSub đổi mới, bạn chỉ cần lên Google tìm link mới, copy rồi nhấn [u] để dán thẳng vào đây!",
        )
        .block(info_block)
        .wrap(Wrap { trim: true });
        frame.render_widget(placeholder, right_chunks[0]);

        let empty_ep = Block::default()
            .title(" Danh sách tập ")
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::DarkGray));
        frame.render_widget(empty_ep, right_chunks[1]);
    }
}

fn draw_status_bar(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let player_badge = if app.is_termux {
        "Termux Intent (mpv-android/VLC)"
    } else {
        "Desktop (mpv)"
    };
    let spinner = if app.is_loading { "⏳ " } else { "✅ " };

    let footer_title = format!(
        " Proxy: 127.0.0.1:{} │ Player: {} │ [j/k] Di chuyển [Tab] Đổi cột [b/B] Bookmark [h] Lịch sử [s] Server [q] Thoát ",
        app.proxy_port, player_badge
    );

    let bar = Paragraph::new(format!(" {spinner}{}", app.status_msg)).block(
        Block::default()
            .title(footer_title)
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::Green)),
    );
    frame.render_widget(bar, area);
}

use crate::app::{App, AsyncEvent, FocusPane, InputMode, ListSource};
use ani_core::models::WatchProgress;
use ani_core::AniCore;
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use std::time::Duration;
use tokio::sync::mpsc::UnboundedSender;

pub fn poll_key_event(timeout: Duration) -> anyhow::Result<Option<KeyEvent>> {
    if event::poll(timeout)? {
        if let Event::Key(key) = event::read()? {
            if key.kind == KeyEventKind::Press {
                return Ok(Some(key));
            }
        }
    }
    Ok(None)
}

pub fn handle_key_event(
    app: &mut App,
    key: KeyEvent,
    core: &AniCore,
    tx: &UnboundedSender<AsyncEvent>,
) {
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
        app.should_quit = true;
        return;
    }

    match app.input_mode {
        InputMode::Search => match key.code {
            KeyCode::Esc => {
                app.input_mode = InputMode::Normal;
                app.status_msg = "Đã hủy tìm kiếm.".to_string();
            }
            KeyCode::Backspace => {
                app.search_input.pop();
            }
            KeyCode::Enter => {
                app.input_mode = InputMode::Normal;
                let query = app.search_input.trim().to_string();
                if !query.is_empty() {
                    app.is_loading = true;
                    app.status_msg = format!("Đang tìm kiếm '{query}'...");
                    let c = core.clone();
                    let t = tx.clone();
                    tokio::spawn(async move {
                        let res = c.search_anime(&query, 1).await.map_err(|e| e.to_string());
                        let _ = t.send(AsyncEvent::SearchLoaded(query, res));
                    });
                }
            }
            KeyCode::Char(ch) => {
                app.search_input.push(ch);
            }
            _ => {}
        },
        InputMode::DomainUpdate => match key.code {
            KeyCode::Esc => {
                app.input_mode = InputMode::Normal;
                app.status_msg = "Đã đóng ô cập nhật link nguồn.".to_string();
            }
            KeyCode::Backspace => {
                app.domain_input.pop();
            }
            KeyCode::Enter => {
                app.input_mode = InputMode::Normal;
                let raw = app.domain_input.trim().to_string();
                if !raw.is_empty() {
                    app.is_loading = true;
                    app.status_msg = format!("Đang kiểm tra & lưu link mới: {raw} ...");
                    let c = core.clone();
                    let t = tx.clone();
                    tokio::spawn(async move {
                        let res = c.apply_pasted_domain(&raw).await.map_err(|e| e.to_string());
                        let _ = t.send(AsyncEvent::DomainUpdated(res));
                    });
                }
            }
            KeyCode::Char(ch) => {
                app.domain_input.push(ch);
            }
            _ => {}
        },
        InputMode::Normal => match key.code {
            KeyCode::Char('q') => app.should_quit = true,
            KeyCode::Char('/') => {
                app.input_mode = InputMode::Search;
                app.status_msg =
                    "Nhập tên anime cần tìm rồi nhấn Enter (Esc để thoát)...".to_string();
            }
            KeyCode::Char('u') => {
                app.input_mode = InputMode::DomainUpdate;
                app.domain_input.clear();
                app.status_msg =
                    "Dán link AnimeVietSub mới tìm được vào ô trên rồi nhấn Enter...".to_string();
            }
            KeyCode::Tab | KeyCode::Left | KeyCode::Right | KeyCode::Char('l') => {
                app.focus = match app.focus {
                    FocusPane::List => FocusPane::Episodes,
                    FocusPane::Episodes => FocusPane::List,
                };
            }
            KeyCode::Char('j') | KeyCode::Down => app.move_down(),
            KeyCode::Char('k') | KeyCode::Up => app.move_up(),
            KeyCode::Char('g') => {
                app.is_loading = true;
                app.status_msg = "Đang tải lại Trang chủ...".to_string();
                let c = core.clone();
                let t = tx.clone();
                tokio::spawn(async move {
                    let res = c.get_home().await.map_err(|e| e.to_string());
                    let _ = t.send(AsyncEvent::HomeLoaded(res));
                });
            }
            KeyCode::Char('b') => {
                if let Some(item) = app.selected_anime_item() {
                    let title = item.title.clone();
                    let c = core.clone();
                    let t = tx.clone();
                    tokio::spawn(async move {
                        let res = c
                            .toggle_bookmark(item)
                            .await
                            .map(|added| (title, added))
                            .map_err(|e| e.to_string());
                        let _ = t.send(AsyncEvent::BookmarkToggled(res));
                    });
                }
            }
            KeyCode::Char('B') => {
                app.is_loading = true;
                app.status_msg = "Đang tải Tủ phim (Bookmarks)...".to_string();
                let c = core.clone();
                let t = tx.clone();
                tokio::spawn(async move {
                    let res = c.get_bookmarks().await.map_err(|e| e.to_string());
                    let _ = t.send(AsyncEvent::BookmarksLoaded(res));
                });
            }
            KeyCode::Char('h') => {
                app.is_loading = true;
                app.status_msg = "Đang tải Lịch sử xem...".to_string();
                let c = core.clone();
                let t = tx.clone();
                tokio::spawn(async move {
                    let res = c.get_watch_history(50).await.map_err(|e| e.to_string());
                    let _ = t.send(AsyncEvent::HistoryLoaded(res));
                });
            }
            KeyCode::Char('s') => {
                if let Some(next_srv) = app.cycle_server() {
                    let srv_label = app
                        .available_servers
                        .iter()
                        .find(|s| s.is_active)
                        .map(|s| s.name.clone())
                        .unwrap_or_else(|| next_srv.clone());

                    if let Some(ref detail) = app.current_detail {
                        if let Some(ep) = detail.episodes.get(app.selected_ep_idx) {
                            app.is_loading = true;
                            app.status_msg = format!(
                                "Đang đổi sang Server {} cho {} - Tập {}...",
                                srv_label, detail.title, ep.name
                            );
                            let c = core.clone();
                            let t = tx.clone();
                            let anime_id = detail.id.clone();
                            let title = detail.title.clone();
                            let poster_url = detail.poster_url.clone();
                            let ep_id = ep.id.clone();
                            let ep_name = ep.name.clone();
                            tokio::spawn(async move {
                                let result = c
                                    .get_stream_url(&ep_id, Some(&next_srv))
                                    .await
                                    .map_err(|e| e.to_string());
                                let _ = t.send(AsyncEvent::StreamReady {
                                    anime_id,
                                    title,
                                    poster_url,
                                    ep_id,
                                    ep_name,
                                    result,
                                });
                            });
                            return;
                        }
                    }
                    app.status_msg =
                        format!("Đã chuyển sang server: {srv_label} (nhấn Enter để phát)");
                } else {
                    app.status_msg =
                        "Hãy mở phát một tập trước để tải danh sách server (DU / DU #2 / HDX)."
                            .to_string();
                }
            }
            KeyCode::Enter => match app.focus {
                FocusPane::List => {
                    if let Some(anime_id) = app.selected_anime_id() {
                        app.is_loading = true;
                        app.status_msg = format!("Đang tải thông tin phim ({anime_id})...");
                        let c = core.clone();
                        let t = tx.clone();
                        tokio::spawn(async move {
                            let res = c
                                .get_anime_detail(&anime_id)
                                .await
                                .map_err(|e| e.to_string());
                            let _ = t.send(AsyncEvent::DetailLoaded(res));
                        });
                    }
                }
                FocusPane::Episodes => {
                    if let Some(ref detail) = app.current_detail {
                        if let Some(ep) = detail.episodes.get(app.selected_ep_idx) {
                            app.is_loading = true;
                            app.status_msg = format!(
                                "Đang lấy luồng HLS cho {} - Tập {}...",
                                detail.title, ep.name
                            );
                            let c = core.clone();
                            let t = tx.clone();
                            let anime_id = detail.id.clone();
                            let title = detail.title.clone();
                            let poster_url = detail.poster_url.clone();
                            let ep_id = ep.id.clone();
                            let ep_name = ep.name.clone();
                            let srv = app.selected_server_id.clone();
                            tokio::spawn(async move {
                                let result = c
                                    .get_stream_url(&ep_id, srv.as_deref())
                                    .await
                                    .map_err(|e| e.to_string());
                                let _ = t.send(AsyncEvent::StreamReady {
                                    anime_id,
                                    title,
                                    poster_url,
                                    ep_id,
                                    ep_name,
                                    result,
                                });
                            });
                        }
                    }
                }
            },
            _ => {}
        },
    }
}

pub fn handle_async_event(app: &mut App, ev: AsyncEvent, core: &AniCore) {
    app.is_loading = false;
    match ev {
        AsyncEvent::HomeLoaded(Ok(home)) => {
            app.active_domain = home.active_domain;
            let mut merged = home.recent;
            if merged.is_empty() {
                merged = home.banner;
            }
            app.items = merged;
            app.list_source = ListSource::Home;
            app.selected_list_idx = 0;
            if let Some(warn) = home.domain_warning {
                app.status_msg = format!("Cảnh báo nguồn: {warn} (Nhấn 'u' để dán link mới)");
            } else {
                app.status_msg = format!(
                    "Trang chủ sẵn sàng ({} phim) — Nguồn: {}",
                    app.items.len(),
                    app.active_domain
                );
            }
        }
        AsyncEvent::HomeLoaded(Err(e)) => {
            app.status_msg = format!("Lỗi tải trang chủ: {e} (Nhấn 'u' để dán link mới)");
        }
        AsyncEvent::SearchLoaded(q, Ok(results)) => {
            let count = results.len();
            app.items = results;
            app.list_source = ListSource::Search;
            app.selected_list_idx = 0;
            app.focus = FocusPane::List;
            app.status_msg = format!("Tìm thấy {count} kết quả cho '{q}'.");
        }
        AsyncEvent::SearchLoaded(q, Err(e)) => {
            app.status_msg = format!("Lỗi tìm '{q}': {e}");
        }
        AsyncEvent::DetailLoaded(Ok(detail)) => {
            let ep_count = detail.episodes.len();
            let title = detail.title.clone();
            app.current_detail = Some(detail);
            app.selected_ep_idx = 0;
            app.available_servers.clear();
            app.selected_server_id = None;
            if ep_count > 0 {
                app.focus = FocusPane::Episodes;
            }
            app.status_msg =
                format!("Đã tải '{title}' ({ep_count} tập). Chọn tập và nhấn Enter để xem.");
        }
        AsyncEvent::DetailLoaded(Err(e)) => {
            app.status_msg = format!("Lỗi tải chi tiết phim: {e}");
        }
        AsyncEvent::StreamReady {
            anime_id,
            title,
            poster_url,
            ep_id,
            ep_name,
            result: Ok(stream),
        } => {
            app.available_servers = stream.servers;
            app.selected_server_id = Some(stream.active_server.clone());
            let full_title = format!("{title} - Tập {ep_name}");

            let resume_sec = app
                .history_items
                .iter()
                .find(|h| h.anime_id == anime_id && h.ep_id == ep_id)
                .map(|h| h.position_sec)
                .unwrap_or(0);

            // Lưu vào lịch sử xem
            let c_save = core.clone();
            let progress = WatchProgress {
                anime_id,
                provider: "avs".to_string(),
                title,
                poster_url,
                ep_id,
                ep_name,
                position_sec: resume_sec,
                duration_sec: 0,
                updated_at: 0,
            };
            tokio::spawn(async move {
                let _ = c_save.save_watch_progress(progress).await;
            });

            match ani_core::player::launch_external_player(
                &stream.proxy_url,
                &full_title,
                resume_sec,
                "is.xyz.mpv",
            ) {
                Ok(()) => {
                    app.status_msg = format!(
                        "Đang phát '{full_title}' qua Local Proxy ({})",
                        stream.proxy_url
                    );
                }
                Err(err) => {
                    app.status_msg = format!(
                        "Stream sẵn sàng ({}) nhưng mở Player lỗi: {err}",
                        stream.proxy_url
                    );
                }
            }
        }
        AsyncEvent::StreamReady { result: Err(e), .. } => {
            app.status_msg = format!("Không lấy được luồng phát: {e} (Thử nhấn 's' đổi server)");
        }
        AsyncEvent::BookmarksLoaded(Ok(list)) => {
            let count = list.len();
            app.items = list;
            app.list_source = ListSource::Bookmarks;
            app.selected_list_idx = 0;
            app.focus = FocusPane::List;
            app.status_msg = format!("Tủ phim đã lưu ({count} anime).");
        }
        AsyncEvent::BookmarksLoaded(Err(e)) => {
            app.status_msg = format!("Lỗi đọc bookmark: {e}");
        }
        AsyncEvent::HistoryLoaded(Ok(list)) => {
            let count = list.len();
            app.history_items = list;
            app.list_source = ListSource::History;
            app.selected_list_idx = 0;
            app.focus = FocusPane::List;
            app.status_msg = format!("Lịch sử xem gần đây ({count} mục).");
        }
        AsyncEvent::HistoryLoaded(Err(e)) => {
            app.status_msg = format!("Lỗi đọc lịch sử: {e}");
        }
        AsyncEvent::BookmarkToggled(Ok((title, added))) => {
            if added {
                app.status_msg =
                    format!("Đã lưu '{title}' vào Bookmark (Nhấn Shift+B để mở tủ phim).");
            } else {
                app.status_msg = format!("Đã xóa '{title}' khỏi Bookmark.");
            }
        }
        AsyncEvent::BookmarkToggled(Err(e)) => {
            app.status_msg = format!("Lỗi lưu bookmark: {e}");
        }
        AsyncEvent::DomainUpdated(Ok(status)) => {
            app.active_domain = status.normalized_origin.clone();
            app.status_msg = format!("{} (Nhấn 'g' để tải lại Trang chủ)", status.message);
        }
        AsyncEvent::DomainUpdated(Err(e)) => {
            app.status_msg = format!("Link không hợp lệ: {e}");
        }
    }
}

pub mod commands;

use ani_core::AniCore;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::Manager;
use tokio::sync::OnceCell;

pub struct AppState {
    data_dir: PathBuf,
    core_cell: Arc<OnceCell<AniCore>>,
}

impl AppState {
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            data_dir,
            core_cell: Arc::new(OnceCell::new()),
        }
    }

    pub async fn core(&self) -> Result<AniCore, String> {
        let dir = self.data_dir.clone();
        self.core_cell
            .get_or_try_init(|| async move { AniCore::new(dir).await.map_err(|e| e.to_string()) })
            .await
            .cloned()
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_os::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| std::env::temp_dir().join("ani-rs"));

            let state = AppState::new(data_dir);
            let warmup_state = state.core_cell.clone();
            let warmup_dir = state.data_dir.clone();
            app.manage(state);

            // Khởi động sẵn AniCore + Local HLS Proxy dưới nền mà không chặn luồng UI chính của Android
            tauri::async_runtime::spawn(async move {
                let _ = warmup_state
                    .get_or_try_init(|| async move {
                        AniCore::new(warmup_dir).await.map_err(|e| e.to_string())
                    })
                    .await;
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_home,
            commands::search_anime,
            commands::get_anime_detail,
            commands::get_stream_url,
            commands::save_watch_progress,
            commands::get_watch_history,
            commands::toggle_bookmark,
            commands::get_bookmarks,
            commands::get_settings,
            commands::update_settings,
            commands::test_domain_connection,
            commands::ensure_proxy_alive,
            commands::open_external_player,
        ]);

    if let Err(err) = builder.run(tauri::generate_context!()) {
        eprintln!("Lỗi khởi chạy ứng dụng Tauri ani-rs: {err}");
    }
}

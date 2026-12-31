use crate::AppState;
use ani_core::models::{
    AnimeDetail, AnimeItem, AppSettings, DomainStatus, HomeData, PlayableStream, WatchProgress,
};
use tauri::State;

#[tauri::command]
pub async fn get_home(state: State<'_, AppState>) -> Result<HomeData, String> {
    let core = state.core().await?;
    core.get_home().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn search_anime(
    state: State<'_, AppState>,
    query: String,
    page: u32,
) -> Result<Vec<AnimeItem>, String> {
    let core = state.core().await?;
    core.search_anime(&query, page)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_anime_detail(
    state: State<'_, AppState>,
    anime_id: String,
) -> Result<AnimeDetail, String> {
    let core = state.core().await?;
    core.get_anime_detail(&anime_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_stream_url(
    state: State<'_, AppState>,
    ep_id: String,
    server_id: Option<String>,
) -> Result<PlayableStream, String> {
    let core = state.core().await?;
    core.get_stream_url(&ep_id, server_id.as_deref())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn save_watch_progress(
    state: State<'_, AppState>,
    progress: WatchProgress,
) -> Result<(), String> {
    let core = state.core().await?;
    core.save_watch_progress(progress)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_watch_history(
    state: State<'_, AppState>,
    limit: u32,
) -> Result<Vec<WatchProgress>, String> {
    let core = state.core().await?;
    core.get_watch_history(limit)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn toggle_bookmark(
    state: State<'_, AppState>,
    item: AnimeItem,
) -> Result<bool, String> {
    let core = state.core().await?;
    core.toggle_bookmark(item).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_bookmarks(state: State<'_, AppState>) -> Result<Vec<AnimeItem>, String> {
    let core = state.core().await?;
    core.get_bookmarks().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_settings(state: State<'_, AppState>) -> Result<AppSettings, String> {
    let core = state.core().await?;
    core.get_settings().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn update_settings(
    state: State<'_, AppState>,
    settings: AppSettings,
) -> Result<(), String> {
    let core = state.core().await?;
    core.update_settings(settings)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn test_domain_connection(
    state: State<'_, AppState>,
    url: String,
) -> Result<DomainStatus, String> {
    let core = state.core().await?;
    core.test_domain_connection(&url)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn ensure_proxy_alive(state: State<'_, AppState>) -> Result<u16, String> {
    let core = state.core().await?;
    core.ensure_proxy_alive().await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn open_external_player(
    state: State<'_, AppState>,
    proxy_url: String,
    title: String,
    position_sec: u64,
) -> Result<(), String> {
    let core = state.core().await?;
    core.launch_external_player(&proxy_url, &title, position_sec)
        .await
        .map_err(|e| e.to_string())
}

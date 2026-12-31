use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AnimeItem {
    pub id: String,
    pub title: String,
    pub alt_title: Option<String>,
    pub poster_url: String,
    pub latest_ep: Option<String>,
    pub rating: Option<f32>,
    pub year: Option<u16>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AnimeDetail {
    pub id: String,
    pub title: String,
    pub alt_title: Option<String>,
    pub poster_url: String,
    pub banner_url: Option<String>,
    pub synopsis: String,
    pub genres: Vec<String>,
    pub status: Option<String>,
    pub year: Option<u16>,
    pub rating: Option<f32>,
    pub episodes: Vec<Episode>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Episode {
    pub id: String,
    pub name: String,
    pub slug: String,
    pub number: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum StreamFormat {
    Hls,
    Mp4,
    Iframe,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ServerOption {
    pub id: String,
    pub name: String,
    pub is_active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamSource {
    pub url: String,
    pub raw_m3u8: Option<String>,
    pub headers: HashMap<String, String>,
    pub format: StreamFormat,
    pub servers: Vec<ServerOption>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlayableStream {
    pub proxy_url: String,
    pub original_url: String,
    pub format: StreamFormat,
    pub servers: Vec<ServerOption>,
    pub active_server: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WatchProgress {
    pub anime_id: String,
    pub provider: String,
    pub title: String,
    pub poster_url: String,
    pub ep_id: String,
    pub ep_name: String,
    pub position_sec: u64,
    pub duration_sec: u64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HomeData {
    pub banner: Vec<AnimeItem>,
    pub recent: Vec<AnimeItem>,
    pub trending: Vec<AnimeItem>,
    pub continue_watching: Vec<WatchProgress>,
    pub active_domain: String,
    pub domain_warning: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PlayerMode {
    #[default]
    InApp,
    External,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppSettings {
    /// Link/domain người dùng tự dán (có thể dán cả link bài phim, hệ thống tự cắt lấy origin)
    pub custom_domain: String,
    /// Link file domains.json trên GitHub Raw để tự cập nhật danh sách mirror
    pub remote_domains_url: String,
    /// Bật DNS-over-HTTPS (1.1.1.1 / 8.8.8.8) vượt chặn DNS nhà mạng VN
    pub enable_doh: bool,
    /// "cloudflare" (1.1.1.1) hoặc "google" (8.8.8.8)
    pub doh_provider: String,
    /// Chế độ phát: InApp (hls.js) hoặc External (mpv-android / VLC / MX Player)
    pub player_mode: PlayerMode,
    /// Package Android ưu tiên khi mở External Player (vd: "is.xyz.mpv")
    pub external_player_pkg: String,
    /// Cookie tùy chọn người dùng dán từ trình duyệt nếu domain bật Cloudflare Challenge
    pub custom_cookie: String,
    /// User-Agent tùy chọn (nếu dùng cf_clearance cần khớp User-Agent trình duyệt)
    pub custom_user_agent: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DomainStatus {
    pub url: String,
    pub normalized_origin: String,
    pub reachable: bool,
    pub fingerprint_valid: bool,
    pub anti_bot_detected: bool,
    pub redirected_to: Option<String>,
    pub latency_ms: u64,
    pub status_code: Option<u16>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DomainsConfig {
    pub provider: Option<String>,
    pub updated_at: Option<String>,
    pub primary: String,
    #[serde(default)]
    pub upstream_feeds: Vec<String>,
    #[serde(default)]
    pub shortlink_redirects: Vec<String>,
    #[serde(default)]
    pub mirrors: Vec<String>,
    #[serde(default)]
    pub fingerprints: Vec<String>,
}

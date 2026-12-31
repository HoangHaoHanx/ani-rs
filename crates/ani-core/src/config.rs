use crate::error::{CoreError, CoreResult};
use crate::models::{AppSettings, DomainsConfig, PlayerMode};
use std::path::{Path, PathBuf};
use url::Url;

pub const DEFAULT_PROVIDER_ID: &str = "avs";
pub const DEFAULT_REMOTE_DOMAINS_URL: &str =
    "https://raw.githubusercontent.com/HoangHaoHanx/ani-rs/main/domains.json";
pub const BUNDLED_DOMAINS_JSON: &str = include_str!("../../../domains.json");

#[derive(Debug, Clone)]
pub struct CoreConfig {
    pub data_dir: PathBuf,
    pub db_path: PathBuf,
    pub remote_domains_url: String,
}

impl CoreConfig {
    pub fn new(data_dir: PathBuf) -> Self {
        let db_path = data_dir.join("ani_rs.sqlite3");
        Self {
            data_dir,
            db_path,
            remote_domains_url: DEFAULT_REMOTE_DOMAINS_URL.to_string(),
        }
    }

    pub fn ensure_dirs(&self) -> CoreResult<()> {
        if !self.data_dir.exists() {
            std::fs::create_dir_all(&self.data_dir)?;
        }
        Ok(())
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }
}

pub fn default_app_settings(remote_domains_url: &str) -> AppSettings {
    AppSettings {
        custom_domain: String::new(),
        remote_domains_url: remote_domains_url.to_string(),
        enable_doh: true,
        doh_provider: "cloudflare".to_string(),
        player_mode: PlayerMode::InApp,
        external_player_pkg: "is.xyz.mpv".to_string(),
        custom_cookie: String::new(),
        custom_user_agent: String::new(),
    }
}

pub fn parse_bundled_domains_config() -> CoreResult<DomainsConfig> {
    serde_json::from_str(BUNDLED_DOMAINS_JSON)
        .map_err(|e| CoreError::Parse(format!("Lỗi đọc domains.json mặc định: {e}")))
}

/// Chuẩn hóa bất kỳ chuỗi URL/tên miền nào người dùng copy & dán vào thành Origin chuẩn (`https://domain.tld`).
/// Ví dụ:
/// - `"animevietsub.zone"` -> `"https://animevietsub.zone"`
/// - `"https://animevietsub.bid/phim/dao-hai-tac-a1/tap-1.html"` -> `"https://animevietsub.bid"`
pub fn normalize_domain_input(raw: &str) -> CoreResult<String> {
    let trimmed = raw.trim().trim_matches('"').trim_matches('\'').trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidInput(
            "Link tên miền không được để trống".to_string(),
        ));
    }

    let with_scheme = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else if let Some(stripped) = trimmed.strip_prefix("//") {
        format!("https://{stripped}")
    } else {
        format!("https://{trimmed}")
    };

    let parsed = Url::parse(&with_scheme).map_err(|e| {
        CoreError::InvalidInput(format!("Link không đúng định dạng URL ({raw}): {e}"))
    })?;

    let scheme = parsed.scheme();
    if scheme != "http" && scheme != "https" {
        return Err(CoreError::InvalidInput(format!(
            "Chỉ hỗ trợ giao thức http hoặc https, nhận được: {scheme}"
        )));
    }

    let host = parsed
        .host_str()
        .ok_or_else(|| CoreError::InvalidInput(format!("Không tìm thấy host trong link: {raw}")))?;

    if !host.contains('.') && host != "localhost" && host != "127.0.0.1" {
        return Err(CoreError::InvalidInput(format!(
            "Tên miền không hợp lệ: {host}"
        )));
    }

    let origin = match parsed.port() {
        Some(port) => format!("{scheme}://{}:{port}", host.to_lowercase()),
        None => format!("{scheme}://{}", host.to_lowercase()),
    };

    Ok(origin)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_domain_input_variants() {
        assert_eq!(
            normalize_domain_input("animevietsub.zone").unwrap(),
            "https://animevietsub.zone"
        );
        assert_eq!(
            normalize_domain_input(
                "  https://AnimeVietSub.BID/phim/dao-hai-tac-a1/tap-100.html?x=1  "
            )
            .unwrap(),
            "https://animevietsub.bid"
        );
        assert_eq!(
            normalize_domain_input("http://localhost:8080/test").unwrap(),
            "http://localhost:8080"
        );
        assert!(normalize_domain_input("").is_err());
        assert!(normalize_domain_input("khong_phai_domain").is_err());
    }

    #[test]
    fn test_bundled_domains_json_valid() {
        let cfg = parse_bundled_domains_config().unwrap();
        assert!(!cfg.primary.is_empty());
        assert!(!cfg.mirrors.is_empty());
    }
}

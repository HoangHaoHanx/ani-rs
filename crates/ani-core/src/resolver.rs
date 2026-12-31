use crate::config::{normalize_domain_input, parse_bundled_domains_config};
use crate::db::Database;
use crate::error::{CoreError, CoreResult};
use crate::models::{DomainStatus, DomainsConfig};
use crate::network::{origin_string, FetchedText, NetworkClient};
use serde::Deserialize;
use std::collections::HashSet;
use std::time::Instant;

const ACTIVE_DOMAIN_CACHE_KEY: &str = "active_domain:avs";
const DOMAIN_CACHE_TTL_SECS: i64 = 12 * 3600; // 12 giờ theo đặc tả Mục 4.D

#[derive(Debug, Deserialize)]
struct UpstreamTransformJson {
    scheme: Option<String>,
    host: Option<String>,
    #[serde(default)]
    old_host: Vec<String>,
}

#[derive(Clone)]
pub struct DomainResolver {
    db: Database,
    net: NetworkClient,
    default_remote_domains_url: String,
}

impl DomainResolver {
    pub fn new(db: Database, net: NetworkClient, default_remote_domains_url: String) -> Self {
        Self {
            db,
            net,
            default_remote_domains_url,
        }
    }

    /// Kiểm tra dấu vân tay HTML (HTML Fingerprint) để phân biệt trang AnimeVietSub thật
    /// với trang chặn của nhà mạng (vốn cũng trả về HTTP 200) hoặc trang chống bot Cloudflare.
    pub fn inspect_html_response(
        fetched: &FetchedText,
        extra_fingerprints: &[String],
    ) -> (bool, bool) {
        let lower = fetched.body.to_lowercase();

        // Nhận diện trang chống bot Cloudflare / Turnstile (KHÔNG tự động vượt/solve theo quy tắc an toàn)
        let has_cf_header = fetched
            .headers
            .get("cf-mitigated")
            .and_then(|v| v.to_str().ok())
            .map(|v| v.contains("challenge"))
            .unwrap_or(false);

        let is_cf_challenge_page = (fetched.status == 403 || fetched.status == 503)
            && (lower.contains("cf-turnstile")
                || lower.contains("<title>just a moment...</title>")
                || lower.contains("/cdn-cgi/challenge-platform/"));

        let anti_bot = has_cf_header || is_cf_challenge_page;

        // Dấu vân tay đặc trưng của DOM nguồn AnimeVietSub
        let builtin_markers = [
            "tpostmv",
            "movielist",
            "list-episode",
            "watch_button_more",
            "single-home",
            "animevietsub",
        ];

        let mut match_count = builtin_markers
            .iter()
            .filter(|m| lower.contains(**m))
            .count();

        for fp in extra_fingerprints {
            if !fp.is_empty() && lower.contains(&fp.to_lowercase()) {
                match_count += 1;
            }
        }

        // Phải HTTP 200..300, không phải anti-bot stub, và khớp ít nhất 2 dấu hiệu DOM đặc trưng
        let valid = (200..300).contains(&fetched.status) && !anti_bot && match_count >= 2;
        (valid, anti_bot)
    }

    /// Kiểm tra trực tiếp một URL bất kỳ do người dùng nhập/dán vào (Hợp đồng `test_domain_connection`).
    pub async fn test_domain_connection(&self, raw_url: &str) -> CoreResult<DomainStatus> {
        let normalized = normalize_domain_input(raw_url)?;
        let bundled = parse_bundled_domains_config().ok();
        let fingerprints = bundled.map(|b| b.fingerprints).unwrap_or_default();

        let started = Instant::now();
        match self.net.probe_domain_fast(&normalized).await {
            Ok(fetched) => {
                let latency_ms = started.elapsed().as_millis() as u64;
                let final_origin = origin_string(&fetched.final_url);
                let redirected_to = if final_origin != normalized {
                    Some(final_origin.clone())
                } else {
                    None
                };

                let (fp_valid, anti_bot) = Self::inspect_html_response(&fetched, &fingerprints);

                let message = if fp_valid {
                    if let Some(ref redir) = redirected_to {
                        format!(
                            "Kết nối thành công! Tự động chuyển hướng tới tên miền mới: {redir}"
                        )
                    } else {
                        format!("Kết nối thành công ({latency_ms} ms) — Xác thực đúng nguồn AnimeVietSub.")
                    }
                } else if anti_bot {
                    format!(
                        "Tên miền {final_origin} đang bật Cloudflare Anti-Bot (HTTP {}). Bạn có thể tìm và dán link tên miền phụ (mirror) khác hoặc dán Cookie trình duyệt.",
                        fetched.status
                    )
                } else {
                    format!(
                        "Đã phản hồi HTTP {} nhưng HTML không khớp dấu vân tay nguồn (có thể bị nhà mạng chuyển hướng hoặc sai tên miền).",
                        fetched.status
                    )
                };

                Ok(DomainStatus {
                    url: raw_url.to_string(),
                    normalized_origin: final_origin,
                    reachable: (200..400).contains(&fetched.status),
                    fingerprint_valid: fp_valid,
                    anti_bot_detected: anti_bot,
                    redirected_to,
                    latency_ms,
                    status_code: Some(fetched.status),
                    message,
                })
            }
            Err(err) => Ok(DomainStatus {
                url: raw_url.to_string(),
                normalized_origin: normalized,
                reachable: false,
                fingerprint_valid: false,
                anti_bot_detected: false,
                redirected_to: None,
                latency_ms: started.elapsed().as_millis() as u64,
                status_code: None,
                message: format!("Không thể kết nối: {err}"),
            }),
        }
    }

    /// Cập nhật cache domain sống (dùng khi phát hiện HTTP 301/302 Redirect ở lớp 4 hoặc khi user dán link mới).
    pub async fn cache_working_domain(&self, origin: &str) -> CoreResult<()> {
        let clean = normalize_domain_input(origin)?;
        let json = serde_json::to_string(&clean)
            .map_err(|e| CoreError::Parse(format!("Lỗi serialize domain cache: {e}")))?;
        self.db
            .set_cache(
                ACTIVE_DOMAIN_CACHE_KEY.to_string(),
                json,
                DOMAIN_CACHE_TTL_SECS,
            )
            .await
    }

    pub async fn invalidate_cached_domain(&self) -> CoreResult<()> {
        self.db
            .delete_cache(ACTIVE_DOMAIN_CACHE_KEY.to_string())
            .await
    }

    /// Cơ chế tự dò Domain 4 lớp (Mục 4.D):
    /// 1. Custom URL người dùng tự dán (CLI `--url` hoặc trong Settings)
    /// 2. Cache domain sống gần nhất trong `kv_cache` SQLite (TTL 12h)
    /// 3. Tải `domains.json` từ GitHub Raw + feed `transform.json` + dò shortlink redirect
    /// 4. Theo dõi HTTP Redirect 301/302 + Kiểm tra HTML Fingerprint
    pub async fn resolve_active_domain(&self, cli_override: Option<&str>) -> CoreResult<String> {
        // Lớp 1a: CLI `--url` override
        if let Some(cli_url) = cli_override {
            if !cli_url.trim().is_empty() {
                let norm = normalize_domain_input(cli_url)?;
                let status = self.test_domain_connection(&norm).await?;
                if status.fingerprint_valid {
                    self.cache_working_domain(&status.normalized_origin).await?;
                    return Ok(status.normalized_origin);
                }
                // Nếu user chủ động truyền --url mà bị anti-bot thì báo rõ ngay lý do
                if status.anti_bot_detected {
                    return Err(CoreError::AntiBotBlocked {
                        url: status.normalized_origin,
                        detail: status.message,
                    });
                }
            }
        }

        let settings = self
            .db
            .get_app_settings(self.default_remote_domains_url.clone())
            .await?;

        // Lớp 1b: Custom URL người dùng dán trong Settings
        if !settings.custom_domain.trim().is_empty() {
            if let Ok(norm) = normalize_domain_input(&settings.custom_domain) {
                let status = self.test_domain_connection(&norm).await?;
                if status.fingerprint_valid {
                    self.cache_working_domain(&status.normalized_origin).await?;
                    return Ok(status.normalized_origin);
                }
                if status.anti_bot_detected {
                    return Err(CoreError::AntiBotBlocked {
                        url: status.normalized_origin,
                        detail: status.message,
                    });
                }
            }
        }

        // Lớp 2: Sử dụng ngay cache domain sống trong kv_cache (TTL 12h) không cần tải lại trang chủ 160KB mỗi lần bấm!
        // Nếu domain này chết đột ngột, AniCore sẽ tự invalidate_cached_domain() và dò lại Lớp 3.
        if let Some(cached_json) = self
            .db
            .get_cache(ACTIVE_DOMAIN_CACHE_KEY.to_string())
            .await?
        {
            if let Ok(cached_domain) = serde_json::from_str::<String>(&cached_json) {
                if !cached_domain.is_empty() {
                    return Ok(cached_domain);
                }
            }
        }

        // Lớp 2.5: Thử nhanh tên miền primary đi kèm (< 1 giây) trước khi phải gọi GitHub Raw / bit.ly
        if let Ok(bundled) = parse_bundled_domains_config() {
            if let Ok(status) = self.test_domain_connection(&bundled.primary).await {
                if status.fingerprint_valid {
                    self.cache_working_domain(&status.normalized_origin).await?;
                    return Ok(status.normalized_origin);
                }
            }
        }

        // Lớp 3 & 4: Tập hợp danh sách ứng viên ưu tiên cao nhất (tối đa 5 ứng viên đầu để không bắt người dùng đợi lâu)
        let candidates = self
            .collect_candidate_domains(&settings.remote_domains_url)
            .await;
        let mut last_anti_bot: Option<(String, String)> = None;
        let mut tried = Vec::new();

        for candidate in candidates.into_iter().take(5) {
            tried.push(candidate.clone());
            let status = self.test_domain_connection(&candidate).await?;
            if status.fingerprint_valid {
                self.cache_working_domain(&status.normalized_origin).await?;
                return Ok(status.normalized_origin);
            }
            if status.anti_bot_detected && last_anti_bot.is_none() {
                last_anti_bot = Some((status.normalized_origin, status.message));
            }
        }

        if let Some((url, detail)) = last_anti_bot {
            return Err(CoreError::AntiBotBlocked { url, detail });
        }

        Err(CoreError::DomainResolution(format!(
            "Đã thử {} tên miền ({})",
            tried.len(),
            tried.into_iter().take(4).collect::<Vec<_>>().join(", ")
        )))
    }

    /// Trả về domain cấu hình tốt nhất hiện biết (không ném lỗi khi offline, dùng để hiển thị trên UI/Settings).
    pub async fn best_known_domain_hint(&self, cli_override: Option<&str>) -> String {
        if let Some(u) = cli_override {
            if let Ok(norm) = normalize_domain_input(u) {
                return norm;
            }
        }
        if let Ok(settings) = self
            .db
            .get_app_settings(self.default_remote_domains_url.clone())
            .await
        {
            if let Ok(norm) = normalize_domain_input(&settings.custom_domain) {
                return norm;
            }
        }
        if let Ok(Some(cached)) = self.db.get_cache(ACTIVE_DOMAIN_CACHE_KEY.to_string()).await {
            if let Ok(d) = serde_json::from_str::<String>(&cached) {
                return d;
            }
        }
        parse_bundled_domains_config()
            .map(|c| c.primary)
            .unwrap_or_else(|_| "https://animevietsub.zone".to_string())
    }

    async fn collect_candidate_domains(&self, remote_domains_url: &str) -> Vec<String> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        let mut push_unique = |raw: &str| {
            if let Ok(norm) = normalize_domain_input(raw) {
                if seen.insert(norm.clone()) {
                    out.push(norm);
                }
            }
        };

        let bundled = parse_bundled_domains_config().ok();

        // 1. Thử tải remote domains.json của dự án
        if !remote_domains_url.trim().is_empty() {
            if let Ok(fetched) = self
                .net
                .get_text_with_retry(remote_domains_url, None, None)
                .await
            {
                if (200..300).contains(&fetched.status) {
                    if let Ok(remote_cfg) = serde_json::from_str::<DomainsConfig>(&fetched.body) {
                        push_unique(&remote_cfg.primary);
                        for m in &remote_cfg.mirrors {
                            push_unique(m);
                        }
                    }
                }
            }
        }

        // 2. Tự động hỏi các upstream_feeds (vd: transform.json cập nhật domain mới nhất của cộng đồng)
        if let Some(ref cfg) = bundled {
            for feed_url in &cfg.upstream_feeds {
                if let Ok(fetched) = self.net.get_text_with_retry(feed_url, None, None).await {
                    if (200..300).contains(&fetched.status) {
                        if let Ok(tf) = serde_json::from_str::<UpstreamTransformJson>(&fetched.body)
                        {
                            let scheme = tf.scheme.as_deref().unwrap_or("https");
                            if let Some(host) = tf.host {
                                push_unique(&format!("{scheme}://{host}"));
                            }
                            // 3 domain gần nhất ở cuối mảng old_host đôi khi vẫn còn mở mirror
                            for old in tf.old_host.iter().rev().take(3) {
                                push_unique(&format!("{scheme}://{old}"));
                            }
                        }
                    }
                }
            }

            // 3. Thử dò shortlink redirect (vd: bit.ly/animevietsubtv)
            for short_url in &cfg.shortlink_redirects {
                if let Some(resolved_origin) = self.net.resolve_redirect_origin(short_url).await {
                    push_unique(&resolved_origin);
                }
            }

            // 4. Fallback sang primary + mirrors đi kèm trong bundled domains.json
            push_unique(&cfg.primary);
            for m in &cfg.mirrors {
                push_unique(m);
            }
        }

        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::HeaderMap;
    use reqwest::Url;

    #[test]
    fn test_fingerprint_rejects_isp_block_and_detects_real_dom() {
        let fake_isp_page = FetchedText {
            body: "<html><body><h1>Website bị chặn bởi nhà mạng</h1></body></html>".into(),
            final_url: Url::parse("https://blocked.example.com").unwrap(),
            status: 200,
            headers: HeaderMap::new(),
        };
        let (valid, anti_bot) = DomainResolver::inspect_html_response(&fake_isp_page, &[]);
        assert!(!valid);
        assert!(!anti_bot);

        let real_avs_page = FetchedText {
            body: r#"<html><head><title>AnimeVietsub</title></head><body><ul class="MovieList"><li class="TPostMv"></li></ul></body></html>"#.into(),
            final_url: Url::parse("https://animevietsub.zone").unwrap(),
            status: 200,
            headers: HeaderMap::new(),
        };
        let (valid2, anti_bot2) = DomainResolver::inspect_html_response(&real_avs_page, &[]);
        assert!(valid2);
        assert!(!anti_bot2);
    }
}

use crate::error::{CoreError, CoreResult};
use crate::models::AppSettings;
use hickory_resolver::config::{ResolverConfig, ResolverOpts};
use hickory_resolver::TokioAsyncResolver;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::header::{
    HeaderMap, HeaderName, HeaderValue, ACCEPT, ACCEPT_LANGUAGE, COOKIE, REFERER, USER_AGENT,
};
use reqwest::{Client, Response, Url};
use std::net::{IpAddr, SocketAddr};
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::RwLock;

pub const DEFAULT_BROWSER_UA: &str = "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36";

#[derive(Debug, Clone)]
pub struct NetworkRuntimeOpts {
    pub enable_doh: bool,
    pub doh_provider: String,
    pub custom_cookie: String,
    pub custom_user_agent: String,
}

impl Default for NetworkRuntimeOpts {
    fn default() -> Self {
        Self {
            enable_doh: true,
            doh_provider: "cloudflare".to_string(),
            custom_cookie: String::new(),
            custom_user_agent: String::new(),
        }
    }
}

impl From<&AppSettings> for NetworkRuntimeOpts {
    fn from(s: &AppSettings) -> Self {
        Self {
            enable_doh: s.enable_doh,
            doh_provider: s.doh_provider.clone(),
            custom_cookie: s.custom_cookie.clone(),
            custom_user_agent: s.custom_user_agent.clone(),
        }
    }
}

/// Custom DNS-over-HTTPS Resolver (Cloudflare 1.1.1.1 & Google 8.8.8.8)
/// Tự động fallback sang DNS hệ thống nếu DoH gặp sự cố hoặc người dùng tắt DoH.
pub struct DohDnsResolver {
    cloudflare: TokioAsyncResolver,
    google: TokioAsyncResolver,
    opts: Arc<RwLock<NetworkRuntimeOpts>>,
}

impl DohDnsResolver {
    pub fn new(opts: Arc<RwLock<NetworkRuntimeOpts>>) -> Self {
        let mut cf_opts = ResolverOpts::default();
        cf_opts.timeout = Duration::from_secs(4);
        cf_opts.attempts = 2;

        let mut gg_opts = ResolverOpts::default();
        gg_opts.timeout = Duration::from_secs(4);
        gg_opts.attempts = 2;

        let cloudflare = TokioAsyncResolver::tokio(ResolverConfig::cloudflare_https(), cf_opts);
        let google = TokioAsyncResolver::tokio(ResolverConfig::google_https(), gg_opts);

        Self {
            cloudflare,
            google,
            opts,
        }
    }
}

impl Resolve for DohDnsResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_string();
        let cf = self.cloudflare.clone();
        let gg = self.google.clone();
        let opts_lock = self.opts.clone();

        Box::pin(async move {
            // Fast-path cho IP trực tiếp và localhost
            if host == "localhost" {
                let addrs = vec![SocketAddr::from(([127, 0, 0, 1], 0))];
                let boxed: Addrs = Box::new(addrs.into_iter());
                return Ok(boxed);
            }
            if let Ok(ip) = IpAddr::from_str(&host) {
                let addrs = vec![SocketAddr::new(ip, 0)];
                let boxed: Addrs = Box::new(addrs.into_iter());
                return Ok(boxed);
            }

            let (enable_doh, provider) = {
                let guard = opts_lock.read().await;
                (guard.enable_doh, guard.doh_provider.clone())
            };

            if enable_doh {
                let (primary, secondary) = if provider.eq_ignore_ascii_case("google") {
                    (&gg, &cf)
                } else {
                    (&cf, &gg)
                };

                if let Ok(lookup) = primary.lookup_ip(host.as_str()).await {
                    let addrs: Vec<SocketAddr> =
                        lookup.iter().map(|ip| SocketAddr::new(ip, 0)).collect();
                    if !addrs.is_empty() {
                        let boxed: Addrs = Box::new(addrs.into_iter());
                        return Ok(boxed);
                    }
                }

                if let Ok(lookup) = secondary.lookup_ip(host.as_str()).await {
                    let addrs: Vec<SocketAddr> =
                        lookup.iter().map(|ip| SocketAddr::new(ip, 0)).collect();
                    if !addrs.is_empty() {
                        let boxed: Addrs = Box::new(addrs.into_iter());
                        return Ok(boxed);
                    }
                }

                tracing::warn!("DoH lookup thất bại cho {host}, tự động fallback về DNS hệ thống");
            }

            // Fallback về DNS hệ thống
            let sys_addrs: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0))
                .await
                .map_err(|e| -> Box<dyn std::error::Error + Send + Sync> { Box::new(e) })?
                .collect();

            let boxed: Addrs = Box::new(sys_addrs.into_iter());
            Ok(boxed)
        })
    }
}

#[derive(Debug)]
pub struct FetchedText {
    pub body: String,
    pub final_url: Url,
    pub status: u16,
    pub headers: HeaderMap,
}

#[derive(Clone)]
pub struct NetworkClient {
    client: Client,
    no_redirect_client: Client,
    opts: Arc<RwLock<NetworkRuntimeOpts>>,
}

impl NetworkClient {
    pub fn new(initial_opts: NetworkRuntimeOpts) -> CoreResult<Self> {
        let opts = Arc::new(RwLock::new(initial_opts));
        let resolver = Arc::new(DohDnsResolver::new(opts.clone()));

        let client = Client::builder()
            .dns_resolver(resolver.clone())
            .cookie_store(true)
            .user_agent(DEFAULT_BROWSER_UA)
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::limited(8))
            .build()
            .map_err(|e| CoreError::Network(format!("Không thể khởi tạo HTTP client: {e}")))?;

        let no_redirect_client = Client::builder()
            .dns_resolver(resolver)
            .cookie_store(true)
            .user_agent(DEFAULT_BROWSER_UA)
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| {
                CoreError::Network(format!("Không thể khởi tạo HTTP client (no-redirect): {e}"))
            })?;

        Ok(Self {
            client,
            no_redirect_client,
            opts,
        })
    }

    pub fn raw_client(&self) -> &Client {
        &self.client
    }

    pub async fn update_opts(&self, new_opts: NetworkRuntimeOpts) {
        let mut guard = self.opts.write().await;
        *guard = new_opts;
    }

    async fn build_default_headers(&self, referer: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            ACCEPT,
            HeaderValue::from_static(
                "text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,*/*;q=0.8",
            ),
        );
        headers.insert(
            ACCEPT_LANGUAGE,
            HeaderValue::from_static("vi-VN,vi;q=0.9,en-US;q=0.8,en;q=0.7"),
        );

        if let Some(r) = referer {
            if let Ok(val) = HeaderValue::from_str(r) {
                headers.insert(REFERER, val);
            }
        }

        let guard = self.opts.read().await;
        let ua = if guard.custom_user_agent.trim().is_empty() {
            DEFAULT_BROWSER_UA
        } else {
            guard.custom_user_agent.trim()
        };
        if let Ok(val) = HeaderValue::from_str(ua) {
            headers.insert(USER_AGENT, val);
        }

        if !guard.custom_cookie.trim().is_empty() {
            if let Ok(val) = HeaderValue::from_str(guard.custom_cookie.trim()) {
                headers.insert(COOKIE, val);
            }
        }
        headers
    }

    pub async fn get_text_with_retry(
        &self,
        url: &str,
        referer: Option<&str>,
        extra_headers: Option<&[(&str, &str)]>,
    ) -> CoreResult<FetchedText> {
        let mut headers = self.build_default_headers(referer).await;
        if let Some(extras) = extra_headers {
            for (k, v) in extras {
                if let (Ok(name), Ok(val)) = (HeaderName::from_str(k), HeaderValue::from_str(v)) {
                    headers.insert(name, val);
                }
            }
        }

        let max_attempts = 3usize;
        let mut last_err: Option<CoreError> = None;

        for attempt in 1..=max_attempts {
            match self.client.get(url).headers(headers.clone()).send().await {
                Ok(resp) => {
                    let status = resp.status().as_u16();
                    let final_url = resp.url().clone();
                    let resp_headers = resp.headers().clone();
                    let body = resp.text().await.map_err(|e| {
                        CoreError::Network(format!("Lỗi đọc nội dung từ {url}: {e}"))
                    })?;

                    return Ok(FetchedText {
                        body,
                        final_url,
                        status,
                        headers: resp_headers,
                    });
                }
                Err(err) => {
                    last_err = Some(CoreError::Network(format!(
                        "Request {url} lỗi (lần {attempt}/{max_attempts}): {err}"
                    )));
                    if attempt < max_attempts {
                        tokio::time::sleep(Duration::from_millis(250 * attempt as u64)).await;
                    }
                }
            }
        }

        Err(last_err.unwrap_or_else(|| CoreError::Network(format!("Không thể kết nối tới {url}"))))
    }

    pub async fn post_form_with_retry(
        &self,
        url: &str,
        form: &[(&str, &str)],
        referer: Option<&str>,
    ) -> CoreResult<FetchedText> {
        let mut headers = self.build_default_headers(referer).await;
        headers.insert(
            HeaderName::from_static("x-requested-with"),
            HeaderValue::from_static("XMLHttpRequest"),
        );

        let max_attempts = 2usize;
        let mut last_err: Option<CoreError> = None;

        for attempt in 1..=max_attempts {
            match self
                .client
                .post(url)
                .headers(headers.clone())
                .form(form)
                .send()
                .await
            {
                Ok(resp) => {
                    let status = resp.status().as_u16();
                    let final_url = resp.url().clone();
                    let resp_headers = resp.headers().clone();
                    let body = resp.text().await.map_err(|e| {
                        CoreError::Network(format!("Lỗi đọc phản hồi POST {url}: {e}"))
                    })?;
                    return Ok(FetchedText {
                        body,
                        final_url,
                        status,
                        headers: resp_headers,
                    });
                }
                Err(err) => {
                    last_err = Some(CoreError::Network(format!(
                        "POST {url} lỗi (lần {attempt}/{max_attempts}): {err}"
                    )));
                    if attempt < max_attempts {
                        tokio::time::sleep(Duration::from_millis(300)).await;
                    }
                }
            }
        }

        Err(last_err.unwrap_or_else(|| CoreError::Network(format!("POST thất bại tới {url}"))))
    }

    pub async fn stream_get(
        &self,
        url: &str,
        referer: Option<&str>,
        range: Option<&str>,
    ) -> CoreResult<Response> {
        let mut headers = self.build_default_headers(referer).await;
        if let Some(r) = range {
            if let Ok(val) = HeaderValue::from_str(r) {
                headers.insert(reqwest::header::RANGE, val);
            }
        }
        self.client
            .get(url)
            .headers(headers)
            .send()
            .await
            .map_err(|e| CoreError::Network(format!("Lỗi mở luồng stream {url}: {e}")))
    }

    /// Dò đích đến của một shortlink (vd: bit.ly) mà không cần tải toàn bộ trang đích.
    pub async fn resolve_redirect_origin(&self, short_url: &str) -> Option<String> {
        let mut current = short_url.to_string();
        let short_host = Url::parse(short_url)
            .ok()
            .and_then(|u| u.host_str().map(|s| s.to_lowercase()))?;

        for _ in 0..6 {
            let resp = self.no_redirect_client.get(&current).send().await.ok()?;
            if resp.status().is_redirection() {
                let loc = resp
                    .headers()
                    .get(reqwest::header::LOCATION)?
                    .to_str()
                    .ok()?;
                let next_url = if loc.starts_with("http://") || loc.starts_with("https://") {
                    Url::parse(loc).ok()?
                } else {
                    Url::parse(&current).ok()?.join(loc).ok()?
                };
                current = next_url.to_string();
                if let Some(host) = next_url.host_str() {
                    if host.to_lowercase() != short_host {
                        return Some(origin_string(&next_url));
                    }
                }
            } else {
                break;
            }
        }
        None
    }
}

pub fn origin_string(url: &Url) -> String {
    match (url.host_str(), url.port()) {
        (Some(host), Some(port)) => format!("{}://{}:{port}", url.scheme(), host.to_lowercase()),
        (Some(host), None) => format!("{}://{}", url.scheme(), host.to_lowercase()),
        _ => url.as_str().trim_end_matches('/').to_string(),
    }
}

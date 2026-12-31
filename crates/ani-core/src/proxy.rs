use crate::db::unix_now;
use crate::error::{CoreError, CoreResult};
use crate::network::NetworkClient;
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64_URL;
use base64::Engine;
use bytes::{Bytes, BytesMut};
use futures_util::StreamExt;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio::sync::{oneshot, RwLock};
use tower_http::cors::{Any, CorsLayer};
use url::Url;

const MAX_VIRTUAL_PLAYLISTS: usize = 64;
const VIRTUAL_PLAYLIST_TTL_SECS: i64 = 4 * 3600;
const MAX_FAKE_HEADER_SCAN_BYTES: usize = 65_536;

#[derive(Clone)]
struct VirtualPlaylistEntry {
    raw_m3u8: String,
    base_url: String,
    referer: Option<String>,
    created_at: i64,
}

#[derive(Clone)]
struct ProxyAppState {
    net: NetworkClient,
    port: u16,
    virtual_playlists: Arc<RwLock<HashMap<String, VirtualPlaylistEntry>>>,
}

#[derive(Debug, Deserialize)]
struct ProxyQuery {
    url: String,
    #[serde(default)]
    r#ref: Option<String>,
}

#[derive(Debug, Serialize)]
struct HealthResponse {
    status: &'static str,
    port: u16,
}

pub struct ProxyHandle {
    pub port: u16,
    shutdown_tx: Option<oneshot::Sender<()>>,
    task: tokio::task::JoinHandle<()>,
}

impl ProxyHandle {
    pub fn is_finished(&self) -> bool {
        self.task.is_finished()
    }

    pub fn shutdown(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        self.task.abort();
    }
}

impl Drop for ProxyHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[derive(Clone)]
pub struct ProxyManager {
    net: NetworkClient,
    virtual_playlists: Arc<RwLock<HashMap<String, VirtualPlaylistEntry>>>,
    handle: Arc<RwLock<Option<ProxyHandle>>>,
    seq: Arc<AtomicU64>,
}

impl ProxyManager {
    pub fn new(net: NetworkClient) -> Self {
        Self {
            net,
            virtual_playlists: Arc::new(RwLock::new(HashMap::new())),
            handle: Arc::new(RwLock::new(None)),
            seq: Arc::new(AtomicU64::new(1)),
        }
    }

    /// Đảm bảo Local HLS Proxy đang sống; nếu Android OS đã đóng socket khi app xuống nền,
    /// tự động bind lại `127.0.0.1:0` và trả về port mới.
    pub async fn ensure_alive(&self) -> CoreResult<u16> {
        {
            let guard = self.handle.read().await;
            if let Some(ref h) = *guard {
                if !h.is_finished() && self.probe_health(h.port).await {
                    return Ok(h.port);
                }
            }
        }

        let mut guard = self.handle.write().await;
        if let Some(ref h) = *guard {
            if !h.is_finished() && self.probe_health(h.port).await {
                return Ok(h.port);
            }
        }

        let new_handle = self.spawn_server().await?;
        let port = new_handle.port;
        *guard = Some(new_handle);
        tracing::info!("Local HLS Proxy đang lắng nghe tại http://127.0.0.1:{port}");
        Ok(port)
    }

    async fn probe_health(&self, port: u16) -> bool {
        tokio::time::timeout(
            std::time::Duration::from_millis(800),
            tokio::net::TcpStream::connect(("127.0.0.1", port)),
        )
        .await
        .map(|r| r.is_ok())
        .unwrap_or(false)
    }

    async fn spawn_server(&self) -> CoreResult<ProxyHandle> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| CoreError::Proxy(format!("Không thể bind 127.0.0.1:0: {e}")))?;
        let port = listener
            .local_addr()
            .map_err(|e| CoreError::Proxy(format!("Không lấy được cổng proxy: {e}")))?
            .port();

        let state = ProxyAppState {
            net: self.net.clone(),
            port,
            virtual_playlists: self.virtual_playlists.clone(),
        };

        let cors = CorsLayer::new()
            .allow_origin(Any)
            .allow_methods([Method::GET, Method::HEAD, Method::OPTIONS])
            .allow_headers(Any)
            .expose_headers([
                header::CONTENT_LENGTH,
                header::CONTENT_RANGE,
                header::ACCEPT_RANGES,
                header::CONTENT_TYPE,
            ]);

        let router = Router::new()
            .route("/health", get(handle_health))
            .route("/playlist", get(handle_playlist))
            .route("/virtual/{id}", get(handle_virtual_playlist))
            .route("/segment", get(handle_segment))
            .layer(cors)
            .with_state(state);

        let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();
        let task = tokio::spawn(async move {
            let server = axum::serve(listener, router).with_graceful_shutdown(async move {
                let _ = shutdown_rx.await;
            });
            if let Err(err) = server.await {
                tracing::error!("Local HLS Proxy dừng với lỗi: {err}");
            }
        });

        Ok(ProxyHandle {
            port,
            shutdown_tx: Some(shutdown_tx),
            task,
        })
    }

    pub async fn wrap_playlist_url(
        &self,
        target_url: &str,
        referer: Option<&str>,
    ) -> CoreResult<String> {
        let port = self.ensure_alive().await?;
        Ok(build_proxy_endpoint(port, "playlist", target_url, referer))
    }

    pub async fn wrap_direct_media_url(
        &self,
        target_url: &str,
        referer: Option<&str>,
    ) -> CoreResult<String> {
        let port = self.ensure_alive().await?;
        Ok(build_proxy_endpoint(port, "segment", target_url, referer))
    }

    pub async fn register_virtual_playlist(
        &self,
        raw_m3u8: String,
        base_url: String,
        referer: Option<String>,
    ) -> CoreResult<String> {
        let port = self.ensure_alive().await?;
        let id = format!(
            "vpl_{}_{}.m3u8",
            unix_now(),
            self.seq.fetch_add(1, Ordering::Relaxed)
        );

        let mut map = self.virtual_playlists.write().await;
        let now = unix_now();
        map.retain(|_, v| now - v.created_at < VIRTUAL_PLAYLIST_TTL_SECS);
        if map.len() >= MAX_VIRTUAL_PLAYLISTS {
            if let Some(oldest_key) = map
                .iter()
                .min_by_key(|(_, v)| v.created_at)
                .map(|(k, _)| k.clone())
            {
                map.remove(&oldest_key);
            }
        }
        map.insert(
            id.clone(),
            VirtualPlaylistEntry {
                raw_m3u8,
                base_url,
                referer,
                created_at: now,
            },
        );

        Ok(format!("http://127.0.0.1:{port}/virtual/{id}"))
    }
}

pub fn build_proxy_endpoint(
    port: u16,
    route: &str,
    target_url: &str,
    referer: Option<&str>,
) -> String {
    let u_b64 = B64_URL.encode(target_url.as_bytes());
    match referer.filter(|r| !r.is_empty()) {
        Some(r) => {
            let r_b64 = B64_URL.encode(r.as_bytes());
            format!("http://127.0.0.1:{port}/{route}?url={u_b64}&ref={r_b64}")
        }
        None => format!("http://127.0.0.1:{port}/{route}?url={u_b64}"),
    }
}

fn decode_param(b64: &str) -> Result<String, (StatusCode, String)> {
    let bytes = B64_URL
        .decode(b64.trim().trim_end_matches('='))
        .map_err(|e| (StatusCode::BAD_REQUEST, format!("Base64 query lỗi: {e}")))?;
    String::from_utf8(bytes).map_err(|e| (StatusCode::BAD_REQUEST, format!("UTF-8 query lỗi: {e}")))
}

async fn handle_health(State(state): State<ProxyAppState>) -> impl IntoResponse {
    Json(HealthResponse {
        status: "ok",
        port: state.port,
    })
}

async fn handle_virtual_playlist(
    State(state): State<ProxyAppState>,
    Path(id): Path<String>,
) -> Result<Response, (StatusCode, String)> {
    let entry = {
        let guard = state.virtual_playlists.read().await;
        guard.get(&id).cloned()
    }
    .ok_or_else(|| (StatusCode::NOT_FOUND, "Playlist ảo đã hết hạn".to_string()))?;

    let rewritten = rewrite_m3u8_playlist(
        &entry.raw_m3u8,
        &entry.base_url,
        entry.referer.as_deref(),
        state.port,
    );

    let mut resp = Response::new(Body::from(rewritten));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/vnd.apple.mpegurl"),
    );
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-store, no-cache"),
    );
    Ok(resp)
}

async fn handle_playlist(
    State(state): State<ProxyAppState>,
    Query(q): Query<ProxyQuery>,
) -> Result<Response, (StatusCode, String)> {
    let target_url = decode_param(&q.url)?;
    let referer = match q.r#ref {
        Some(ref r) if !r.is_empty() => Some(decode_param(r)?),
        _ => None,
    };

    let mut extra = Vec::new();
    let origin_val;
    if let Some(ref r) = referer {
        if let Ok(parsed_ref) = Url::parse(r) {
            origin_val = crate::network::origin_string(&parsed_ref);
            extra.push(("Origin", origin_val.as_str()));
        }
    }

    let fetched = state
        .net
        .get_text_with_retry(
            &target_url,
            referer.as_deref(),
            if extra.is_empty() { None } else { Some(&extra) },
        )
        .await
        .map_err(|e| {
            (
                StatusCode::BAD_GATEWAY,
                format!("Lỗi tải playlist gốc: {e}"),
            )
        })?;

    if !(200..300).contains(&fetched.status) {
        return Err((
            StatusCode::BAD_GATEWAY,
            format!("Playlist gốc trả về HTTP {}", fetched.status),
        ));
    }

    let effective_base = fetched.final_url.as_str();
    let rewritten = rewrite_m3u8_playlist(
        &fetched.body,
        effective_base,
        referer.as_deref(),
        state.port,
    );

    let mut resp = Response::new(Body::from(rewritten));
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/vnd.apple.mpegurl"),
    );
    resp.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("no-store, no-cache"),
    );
    Ok(resp)
}

async fn handle_segment(
    State(state): State<ProxyAppState>,
    headers: HeaderMap,
    Query(q): Query<ProxyQuery>,
) -> Result<Response, (StatusCode, String)> {
    let target_url = decode_param(&q.url)?;
    let referer = match q.r#ref {
        Some(ref r) if !r.is_empty() => Some(decode_param(r)?),
        _ => None,
    };

    let range_hdr = headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);

    let is_partial_mid_file = range_hdr
        .as_deref()
        .map(|r| !r.starts_with("bytes=0-"))
        .unwrap_or(false);

    let upstream = state
        .net
        .stream_get(&target_url, referer.as_deref(), range_hdr.as_deref())
        .await
        .map_err(|e| (StatusCode::BAD_GATEWAY, format!("Lỗi tải segment: {e}")))?;

    let status_u16 = upstream.status().as_u16();
    let status = StatusCode::from_u16(status_u16).unwrap_or(StatusCode::BAD_GATEWAY);
    if !status.is_success() && status != StatusCode::PARTIAL_CONTENT {
        return Err((
            StatusCode::BAD_GATEWAY,
            format!("Upstream segment trả về HTTP {status_u16}"),
        ));
    }

    let upstream_headers = upstream.headers().clone();
    let mut byte_stream = upstream.bytes_stream();

    // Đọc chunk đầu tiên để kiểm tra và cắt bỏ header ảnh giả (Fake PNG/GIF) nếu là MPEG-TS
    let mut initial_buf = BytesMut::new();
    while let Some(next_item) = byte_stream.next().await {
        let chunk = next_item.map_err(|e| {
            (
                StatusCode::BAD_GATEWAY,
                format!("Lỗi đọc chunk đầu từ segment: {e}"),
            )
        })?;
        initial_buf.extend_from_slice(&chunk);

        // Nếu không có chữ ký PNG/GIF giả hoặc đã đủ dữ liệu để tìm IEND/0x47 thì dừng gom sớm
        if is_partial_mid_file
            || !looks_like_disguised_image(&initial_buf)
            || try_find_fake_header_offset(&initial_buf).is_some()
            || initial_buf.len() >= MAX_FAKE_HEADER_SCAN_BYTES
        {
            break;
        }
    }

    let (first_clean_bytes, stripped_bytes) = if is_partial_mid_file || initial_buf.is_empty() {
        (initial_buf.freeze(), 0usize)
    } else {
        let frozen = initial_buf.freeze();
        let offset = strip_fake_image_header_offset(&frozen);
        (frozen.slice(offset..), offset)
    };

    // Ghép chunk đầu tiên (đã lọc header giả) với phần còn lại của luồng Zero-Copy
    let head_stream =
        futures_util::stream::once(async move { Ok::<Bytes, std::io::Error>(first_clean_bytes) });
    let tail_stream = byte_stream.map(|res| res.map_err(|e| std::io::Error::other(e.to_string())));
    let combined = head_stream.chain(tail_stream);

    let mut resp = Response::new(Body::from_stream(combined));
    *resp.status_mut() = status;

    // Thiết lập Content-Type phù hợp
    if stripped_bytes > 0 || target_url.contains(".ts") {
        resp.headers_mut()
            .insert(header::CONTENT_TYPE, HeaderValue::from_static("video/mp2t"));
    } else if let Some(ct) = upstream_headers.get(header::CONTENT_TYPE) {
        resp.headers_mut().insert(header::CONTENT_TYPE, ct.clone());
    } else {
        resp.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/octet-stream"),
        );
    }

    // Chỉ giữ Content-Length nếu không cắt bỏ byte header giả nào
    if stripped_bytes == 0 {
        if let Some(cl) = upstream_headers.get(header::CONTENT_LENGTH) {
            resp.headers_mut()
                .insert(header::CONTENT_LENGTH, cl.clone());
        }
        if let Some(cr) = upstream_headers.get(header::CONTENT_RANGE) {
            resp.headers_mut().insert(header::CONTENT_RANGE, cr.clone());
        }
    }
    if let Some(ar) = upstream_headers.get(header::ACCEPT_RANGES) {
        resp.headers_mut().insert(header::ACCEPT_RANGES, ar.clone());
    }

    Ok(resp)
}

/// Rewrite toàn bộ Master Playlist & Media Playlist sang các endpoint cục bộ của Proxy.
pub fn rewrite_m3u8_playlist(
    raw_m3u8: &str,
    base_url_str: &str,
    referer: Option<&str>,
    port: u16,
) -> String {
    let base_url = Url::parse(base_url_str).ok();
    let is_master =
        raw_m3u8.contains("#EXT-X-STREAM-INF") || raw_m3u8.contains("#EXT-X-I-FRAME-STREAM-INF");
    let uri_attr_re = Regex::new(r#"URI="([^"]+)""#).ok();

    let resolve_uri = |raw_uri: &str| -> String {
        let trimmed = raw_uri.trim();
        if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            return trimmed.to_string();
        }
        if let Some(rest) = trimmed.strip_prefix("//") {
            let scheme = base_url.as_ref().map(|u| u.scheme()).unwrap_or("https");
            return format!("{scheme}://{rest}");
        }
        if let Some(ref base) = base_url {
            if let Ok(joined) = base.join(trimmed) {
                return joined.to_string();
            }
        }
        trimmed.to_string()
    };

    let mut out_lines = Vec::with_capacity(raw_m3u8.lines().count());
    let mut expect_subplaylist_uri = false;

    for line in raw_m3u8.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            out_lines.push(String::new());
            continue;
        }

        if trimmed.starts_with('#') {
            if trimmed.starts_with("#EXT-X-STREAM-INF") {
                expect_subplaylist_uri = true;
            }

            // Rewrite thuộc tính URI="..." trong #EXT-X-KEY (AES-128), #EXT-X-MAP (fMP4), #EXT-X-MEDIA (sub-playlist audio/sub)
            if trimmed.contains("URI=\"") {
                if let Some(ref re) = uri_attr_re {
                    let route = if trimmed.starts_with("#EXT-X-MEDIA")
                        || trimmed.starts_with("#EXT-X-I-FRAME-STREAM-INF")
                    {
                        "playlist"
                    } else {
                        "segment"
                    };

                    let replaced = re.replace_all(trimmed, |caps: &regex::Captures<'_>| {
                        let orig = caps.get(1).map(|m| m.as_str()).unwrap_or_default();
                        let abs = resolve_uri(orig);
                        let proxied = build_proxy_endpoint(port, route, &abs, referer);
                        format!("URI=\"{proxied}\"")
                    });
                    out_lines.push(replaced.into_owned());
                    continue;
                }
            }

            out_lines.push(trimmed.to_string());
            continue;
        }

        // Dòng URI (sub-playlist hoặc media segment)
        let abs_url = resolve_uri(trimmed);
        let looks_like_playlist = expect_subplaylist_uri
            || is_master
            || abs_url
                .split('?')
                .next()
                .map(|p| p.ends_with(".m3u8"))
                .unwrap_or(false);
        expect_subplaylist_uri = false;

        let route = if looks_like_playlist {
            "playlist"
        } else {
            "segment"
        };
        out_lines.push(build_proxy_endpoint(port, route, &abs_url, referer));
    }

    out_lines.join("\n")
}

fn looks_like_disguised_image(buf: &[u8]) -> bool {
    if buf.is_empty() || buf.len() == 16 {
        return false;
    }
    // Lưu ý quan trọng: chữ 'G' trong "GIF87a"/"GIF89a" có mã ASCII đúng bằng 0x47!
    // Vì vậy PHẢI kiểm tra chữ ký GIF trước khi kiểm tra sync byte 0x47 của MPEG-TS.
    if buf.starts_with(b"GIF87a") || buf.starts_with(b"GIF89a") {
        return true;
    }
    if buf[0] == 0x47 {
        return false;
    }
    // MP4 / fMP4 box (`ftyp`, `styp`, `moof`, `sidx`)
    if buf.len() >= 8
        && matches!(
            &buf[4..8],
            b"ftyp" | b"styp" | b"moof" | b"sidx" | b"mdat" | b"moov"
        )
    {
        return false;
    }
    // PNG, JPEG hoặc BMP giả ở đầu file .ts
    buf.starts_with(b"\x89PNG") || buf.starts_with(b"\xFF\xD8\xFF") || buf.starts_with(b"BM")
}

fn try_find_fake_header_offset(buf: &[u8]) -> Option<usize> {
    // 1. Nếu là PNG giả: nhảy chính xác qua cuối chunk IEND (+ 4 byte CRC)
    const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    if buf.starts_with(PNG_SIG) {
        let mut pos = PNG_SIG.len();
        while pos + 12 <= buf.len() {
            let chunk_len =
                u32::from_be_bytes([buf[pos], buf[pos + 1], buf[pos + 2], buf[pos + 3]]) as usize;
            let chunk_type = &buf[pos + 4..pos + 8];
            let next_pos = pos.saturating_add(12).saturating_add(chunk_len);
            if chunk_type == b"IEND" && next_pos <= buf.len() {
                return Some(next_pos);
            }
            if next_pos > buf.len() || chunk_len > MAX_FAKE_HEADER_SCAN_BYTES {
                break;
            }
            pos = next_pos;
        }
    }

    // 2. Quét tìm sync byte 0x47 chuẩn của gói MPEG-TS (kích thước gói 188 byte), bỏ qua chữ ký ảnh ở đầu
    let start_scan = if buf.starts_with(b"\x89PNG") {
        8
    } else if buf.starts_with(b"GIF8") {
        6
    } else {
        2
    };

    if buf.len() > start_scan + 188 {
        for i in start_scan..(buf.len() - 188) {
            if buf[i] == 0x47 && buf[i + 188] == 0x47 {
                return Some(i);
            }
        }
    }

    None
}

/// Trả về vị trí byte bắt đầu thực sự của luồng MPEG-TS sau khi bỏ qua header ảnh giả (PNG/GIF/JPEG).
pub fn strip_fake_image_header_offset(buf: &[u8]) -> usize {
    if !looks_like_disguised_image(buf) {
        return 0;
    }
    if let Some(off) = try_find_fake_header_offset(buf) {
        return off;
    }
    // Trường hợp segment rất ngắn (< 189 byte) nhưng có header GIF/PNG giả: tìm byte 0x47 đầu tiên sau header
    let min_skip = if buf.starts_with(b"\x89PNG") { 8 } else { 6 };
    buf.iter()
        .enumerate()
        .skip(min_skip)
        .find_map(|(idx, &b)| if b == 0x47 { Some(idx) } else { None })
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rewrite_master_and_media_m3u8() {
        let master =
            "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=2500000,RESOLUTION=1920x1080\n1080p/index.m3u8\n";
        let out_master = rewrite_m3u8_playlist(
            master,
            "https://cdn.example.com/hls/ep1/master.m3u8",
            Some("https://animevietsub.zone/"),
            9999,
        );
        assert!(out_master.contains("http://127.0.0.1:9999/playlist?url="));

        let media = "#EXTM3U\n#EXT-X-TARGETDURATION:6\n#EXT-X-KEY:METHOD=AES-128,URI=\"key.bin\"\n#EXTINF:6.0,\nseg001.ts\n";
        let out_media = rewrite_m3u8_playlist(
            media,
            "https://cdn.example.com/hls/ep1/1080p/index.m3u8",
            Some("https://animevietsub.zone/"),
            9999,
        );
        assert!(out_media.contains("URI=\"http://127.0.0.1:9999/segment?url="));
        assert!(out_media
            .lines()
            .last()
            .unwrap()
            .starts_with("http://127.0.0.1:9999/segment?url="));
    }

    #[test]
    fn test_strip_fake_png_and_gif_headers() {
        // Fake PNG với IEND chunk theo sau bởi 2 gói MPEG-TS 188-byte bắt đầu bằng 0x47
        let mut fake_png = Vec::new();
        fake_png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        // IEND chunk: length=0 (4 bytes), "IEND" (4 bytes), CRC (4 bytes)
        fake_png.extend_from_slice(&0u32.to_be_bytes());
        fake_png.extend_from_slice(b"IEND");
        fake_png.extend_from_slice(&[0xAE, 0x42, 0x60, 0x82]);
        let expected_offset = fake_png.len();

        let mut ts_pkt = vec![0u8; 188];
        ts_pkt[0] = 0x47;
        fake_png.extend_from_slice(&ts_pkt);
        fake_png.extend_from_slice(&ts_pkt);

        assert_eq!(strip_fake_image_header_offset(&fake_png), expected_offset);
        assert_eq!(fake_png[strip_fake_image_header_offset(&fake_png)], 0x47);

        // Fake GIF89a header + byte 0x47 rác ở giữa + 2 gói TS thật 188-byte
        let mut fake_gif = b"GIF89a\x10\x00\x47\x99\x00".to_vec();
        let gif_offset = fake_gif.len();
        fake_gif.extend_from_slice(&ts_pkt);
        fake_gif.extend_from_slice(&ts_pkt);

        assert_eq!(strip_fake_image_header_offset(&fake_gif), gif_offset);

        // Khóa AES-128 đúng 16 byte không bao giờ bị cắt nhầm
        let aes_key = [
            0x89, b'P', b'N', b'G', 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12,
        ];
        assert_eq!(strip_fake_image_header_offset(&aes_key), 0);
    }
}

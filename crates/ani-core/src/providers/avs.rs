use crate::error::{CoreError, CoreResult};
use crate::models::{AnimeDetail, AnimeItem, Episode, ServerOption, StreamFormat, StreamSource};
use crate::network::{origin_string, FetchedText, NetworkClient};
use crate::providers::{BoxFuture, Provider, ProviderHome};
use aes::cipher::{KeyIvInit, StreamCipher};
use aes::Aes256;
use aes_gcm::aead::{Aead, KeyInit as AeadKeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::engine::general_purpose::{STANDARD as B64_STD, URL_SAFE_NO_PAD as B64_URL_NO_PAD};
use base64::Engine;
use hmac::{Hmac, Mac};
use regex::Regex;
use reqwest::header::HeaderMap;
use scraper::{ElementRef, Html, Selector};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use url::Url;

type HmacSha256 = Hmac<Sha256>;
type Aes256Ctr = ctr::Ctr128BE<Aes256>;

pub struct AvsProvider {
    net: NetworkClient,
}

impl AvsProvider {
    pub fn new(net: NetworkClient) -> Self {
        Self { net }
    }

    fn normalize_url(base_url: &str, raw: &str) -> String {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return String::new();
        }
        if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            return trimmed.to_string();
        }
        if let Some(rest) = trimmed.strip_prefix("//") {
            return format!("https://{rest}");
        }
        if let Ok(base) = Url::parse(base_url) {
            if let Ok(joined) = base.join(trimmed) {
                return joined.to_string();
            }
        }
        format!(
            "{}/{}",
            base_url.trim_end_matches('/'),
            trimmed.trim_start_matches('/')
        )
    }

    /// Trích xuất anime slug chuẩn (vd: `"dao-hai-tac-a1"`) từ href hoặc ID bất kỳ.
    pub fn extract_anime_slug(raw: &str) -> Option<String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        let path = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            Url::parse(trimmed)
                .ok()
                .map(|u| u.path().to_string())
                .unwrap_or_else(|| trimmed.to_string())
        } else {
            trimmed.to_string()
        };

        let segments: Vec<&str> = path
            .split('/')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();

        if let Some(phim_idx) = segments.iter().position(|s| *s == "phim") {
            if let Some(slug) = segments.get(phim_idx + 1) {
                return Some(slug.trim_end_matches(".html").to_string());
            }
        }

        segments
            .first()
            .map(|s| s.trim_end_matches(".html").to_string())
    }

    fn check_not_blocked(fetched: &FetchedText) -> CoreResult<()> {
        let lower = fetched.body.to_lowercase();
        let is_cf_block = (fetched.status == 403 || fetched.status == 503)
            && (lower.contains("cf-turnstile")
                || lower.contains("<title>just a moment...</title>")
                || lower.contains("/cdn-cgi/challenge-platform/"));
        if is_cf_block {
            return Err(CoreError::AntiBotBlocked {
                url: origin_string(&fetched.final_url),
                detail: format!("HTTP {}", fetched.status),
            });
        }
        if !(200..300).contains(&fetched.status) {
            return Err(CoreError::HttpStatus {
                status: fetched.status,
                url: fetched.final_url.to_string(),
                message: "Máy chủ nguồn trả về mã lỗi".to_string(),
            });
        }
        Ok(())
    }

    fn sel(css: &str) -> Option<Selector> {
        Selector::parse(css).ok()
    }

    fn parse_tpost_card(base_url: &str, card: ElementRef<'_>) -> Option<AnimeItem> {
        let a_sel = Self::sel("a")?;
        let img_sel = Self::sel("img")?;
        let title_sel = Self::sel(".Title")?;

        let href = card
            .select(&a_sel)
            .find_map(|a| a.value().attr("href"))
            .unwrap_or_default();
        let id = Self::extract_anime_slug(href)?;

        let title = card
            .select(&title_sel)
            .next()
            .map(|el| el.text().collect::<String>().trim().to_string())
            .filter(|t| !t.is_empty())?;

        let poster_raw = card
            .select(&img_sel)
            .find_map(|img| {
                img.value()
                    .attr("src")
                    .or_else(|| img.value().attr("data-src"))
                    .or_else(|| img.value().attr("data-cfsrc"))
            })
            .unwrap_or_default();
        let poster_url = Self::normalize_url(base_url, poster_raw);

        let latest_ep = Self::sel(".mli-eps i")
            .and_then(|s| card.select(&s).next())
            .map(|el| el.text().collect::<String>().trim().to_string())
            .map(|ep| {
                if ep == "TẤT" {
                    "Full".to_string()
                } else {
                    ep
                }
            })
            .or_else(|| {
                Self::sel(".AAIco-access_time")
                    .and_then(|s| card.select(&s).next())
                    .map(|el| el.text().collect::<String>().trim().to_string())
            })
            .filter(|s| !s.is_empty());

        let alt_title = Self::sel(".Qlty, .mli-quality")
            .and_then(|s| card.select(&s).next())
            .map(|el| el.text().collect::<String>().trim().to_string())
            .filter(|s| !s.is_empty());

        let rating = Self::sel(".anime-avg-user-rating, .AAIco-star")
            .and_then(|s| card.select(&s).next())
            .and_then(|el| {
                let raw = el.text().collect::<String>();
                let cleaned: String = raw
                    .chars()
                    .filter(|c| c.is_ascii_digit() || *c == '.')
                    .collect();
                cleaned.parse::<f32>().ok()
            });

        let year = Self::sel(".AAIco-date_range")
            .and_then(|s| card.select(&s).next())
            .and_then(|el| {
                let raw = el.text().collect::<String>();
                let digits: String = raw.chars().filter(|c| c.is_ascii_digit()).take(4).collect();
                digits.parse::<u16>().ok()
            });

        Some(AnimeItem {
            id,
            title,
            alt_title,
            poster_url,
            latest_ep,
            rating,
            year,
        })
    }

    fn collect_cards(doc: &Html, base_url: &str, css: &str) -> Vec<AnimeItem> {
        let Some(selector) = Self::sel(css) else {
            return Vec::new();
        };
        let mut seen = HashSet::new();
        let mut items = Vec::new();
        for el in doc.select(&selector) {
            if let Some(item) = Self::parse_tpost_card(base_url, el) {
                if seen.insert(item.id.clone()) {
                    items.push(item);
                }
            }
        }
        items
    }

    pub fn parse_home_html(base_url: &str, html: &str) -> ProviderHome {
        let doc = Html::parse_document(html);

        let mut banner = Self::collect_cards(&doc, base_url, ".MovieListSldCn .TPostMv");
        if banner.is_empty() {
            banner = Self::collect_cards(&doc, base_url, ".MovieListTopCn .TPostMv");
        }

        let mut recent = Self::collect_cards(&doc, base_url, "#single-home .TPostMv");
        if recent.is_empty() {
            recent = Self::collect_cards(&doc, base_url, ".MovieList .TPostMv");
        }

        let mut trending = Self::collect_cards(&doc, base_url, "#hot-home .TPostMv");
        if trending.is_empty() {
            trending = Self::collect_cards(&doc, base_url, "#showTopPhim .TPost");
        }
        if trending.is_empty() {
            trending = Self::collect_cards(&doc, base_url, ".MovieListTopCn .TPostMv");
        }
        if banner.is_empty() {
            banner = recent.iter().take(6).cloned().collect();
        }

        ProviderHome {
            banner,
            recent,
            trending,
        }
    }

    pub fn parse_suggest_html(base_url: &str, html: &str) -> Vec<AnimeItem> {
        let doc = Html::parse_document(html);
        let Some(li_sel) = Self::sel("li:not(.ss-bottom)") else {
            return Vec::new();
        };
        let a_sel = Self::sel("a");
        let title_sel = Self::sel(".ss-title");
        let p_sel = Self::sel("p");
        let bg_re = Regex::new(r#"background-image\s*:\s*url\(['"]?([^'")]+)['"]?\)"#).ok();

        let mut seen = HashSet::new();
        let mut out = Vec::new();

        for li in doc.select(&li_sel) {
            let anchor = a_sel.as_ref().and_then(|s| li.select(s).next());
            let href = anchor
                .and_then(|a| a.value().attr("href"))
                .or_else(|| {
                    title_sel
                        .as_ref()
                        .and_then(|s| li.select(s).next())
                        .and_then(|t| t.value().attr("href"))
                })
                .unwrap_or_default();

            let Some(id) = Self::extract_anime_slug(href) else {
                continue;
            };
            if !seen.insert(id.clone()) {
                continue;
            }

            let title = title_sel
                .as_ref()
                .and_then(|s| li.select(s).next())
                .map(|el| el.text().collect::<String>().trim().to_string())
                .unwrap_or_default();
            if title.is_empty() {
                continue;
            }

            let style_attr = anchor
                .and_then(|a| a.value().attr("style"))
                .unwrap_or_default();
            let poster_raw = bg_re
                .as_ref()
                .and_then(|re| re.captures(style_attr))
                .and_then(|c| c.get(1).map(|m| m.as_str()))
                .unwrap_or_default();

            let latest_ep = p_sel
                .as_ref()
                .and_then(|s| li.select(s).next())
                .map(|el| el.text().collect::<String>().trim().to_string())
                .filter(|s| !s.is_empty());

            out.push(AnimeItem {
                id,
                title,
                alt_title: None,
                poster_url: Self::normalize_url(base_url, poster_raw),
                latest_ep,
                rating: None,
                year: None,
            });
        }
        out
    }

    pub fn parse_detail_and_episodes(
        base_url: &str,
        anime_slug: &str,
        detail_html: &str,
        watch_html: Option<&str>,
    ) -> CoreResult<AnimeDetail> {
        let doc = Html::parse_document(detail_html);

        let title = Self::sel(".TPost .Title, h1.Title, .Title")
            .and_then(|s| doc.select(&s).next())
            .map(|el| el.text().collect::<String>().trim().to_string())
            .filter(|t| !t.is_empty())
            .ok_or_else(|| {
                CoreError::Parse(format!("Không tìm thấy tiêu đề phim cho {anime_slug}"))
            })?;

        let alt_title = Self::sel(".SubTitle, h2.SubTitle")
            .and_then(|s| doc.select(&s).next())
            .map(|el| el.text().collect::<String>().trim().to_string())
            .filter(|s| !s.is_empty());

        let poster_url = Self::sel(".Image img")
            .and_then(|s| doc.select(&s).next())
            .and_then(|img| {
                img.value()
                    .attr("src")
                    .or_else(|| img.value().attr("data-src"))
            })
            .map(|u| Self::normalize_url(base_url, u))
            .unwrap_or_default();

        let banner_url = Self::sel(".TPost.Single .TPostBg img, .TPostBg img")
            .and_then(|s| {
                doc.select(&s)
                    .filter_map(|img| {
                        img.value()
                            .attr("src")
                            .or_else(|| img.value().attr("data-src"))
                    })
                    .find(|src| !src.contains("cast-image"))
            })
            .map(|u| Self::normalize_url(base_url, u))
            .filter(|s| !s.is_empty());

        let synopsis = Self::sel(".Description")
            .and_then(|s| doc.select(&s).next())
            .map(|el| el.text().collect::<String>().trim().to_string())
            .unwrap_or_default();

        let mut genres = Vec::new();
        if let Some(bc_sel) = Self::sel(".breadcrumb li a") {
            let links: Vec<String> = doc
                .select(&bc_sel)
                .map(|a| a.text().collect::<String>().trim().to_string())
                .filter(|t| !t.is_empty())
                .collect();
            if links.len() > 2 {
                for g in &links[1..links.len() - 1] {
                    if !genres.contains(g) {
                        genres.push(g.clone());
                    }
                }
            }
        }
        if genres.is_empty() {
            if let Some(g_sel) = Self::sel(".Genre a") {
                for a in doc.select(&g_sel) {
                    let g = a.text().collect::<String>().trim().to_string();
                    if !g.is_empty() && !genres.contains(&g) {
                        genres.push(g);
                    }
                }
            }
        }

        let mut status = None;
        if let Some(info_sel) = Self::sel(".mvici-left .InfoList li, .InfoList li") {
            for li in doc.select(&info_sel) {
                let txt = li.text().collect::<String>();
                if txt.to_lowercase().contains("trạng thái") {
                    if let Some((_, val)) = txt.split_once(':') {
                        let cleaned = val.trim().to_string();
                        if !cleaned.is_empty() {
                            status = Some(cleaned);
                            break;
                        }
                    }
                }
            }
        }

        let year = Self::sel(".AAIco-date_range a, .AAIco-date_range")
            .and_then(|s| doc.select(&s).next())
            .and_then(|el| {
                let txt = el.text().collect::<String>();
                let digits: String = txt.chars().filter(|c| c.is_ascii_digit()).take(4).collect();
                digits.parse::<u16>().ok()
            });

        let rating = Self::sel("#average_score")
            .and_then(|s| doc.select(&s).next())
            .and_then(|el| el.text().collect::<String>().trim().parse::<f32>().ok())
            .or_else(|| {
                Self::sel("#TPVotes")
                    .and_then(|s| doc.select(&s).next())
                    .and_then(|el| el.value().attr("data-percent"))
                    .and_then(|p| p.parse::<f32>().ok())
                    .map(|p| p / 10.0)
            });

        let ep_source_html = watch_html.unwrap_or(detail_html);
        let episodes = Self::parse_episodes_from_html(anime_slug, ep_source_html);

        Ok(AnimeDetail {
            id: anime_slug.to_string(),
            title,
            alt_title,
            poster_url,
            banner_url,
            synopsis,
            genres,
            status,
            year,
            rating,
            episodes,
        })
    }

    pub fn parse_episodes_from_html(anime_slug: &str, html: &str) -> Vec<Episode> {
        let doc = Html::parse_document(html);
        let Some(ep_sel) = Self::sel("#list-server .list-episode a, ul.list-episode li.episode a")
        else {
            return Vec::new();
        };

        let mut seen_names = HashSet::new();
        let mut episodes = Vec::new();

        for (idx, a) in doc.select(&ep_sel).enumerate() {
            let name = a.text().collect::<String>().trim().to_string();
            if name.is_empty() {
                continue;
            }

            let href = a.value().attr("href").unwrap_or_default().trim();
            let data_id = a.value().attr("data-id").unwrap_or_default().trim();
            let data_play = a.value().attr("data-play").unwrap_or("api").trim();
            let data_hash = a
                .value()
                .attr("data-hash")
                .or_else(|| a.value().attr("data-href"))
                .unwrap_or_default()
                .trim();

            let ep_slug =
                Self::extract_episode_file_slug(href).unwrap_or_else(|| format!("ep-{}", idx + 1));

            // Tránh trùng tập khi có nhiều khối server liệt kê cùng danh sách tập
            let dedup_key = format!("{name}::{data_id}");
            if !seen_names.insert(dedup_key) {
                continue;
            }

            // Mã hóa đủ thông tin (path + data-id + data-play + data-hash) vào ep.id để
            // fetch_stream vừa tải được trang tập (cho PLAYER_DATA v1.35+) vừa gọi được /ajax/player!
            let ep_id = if !href.is_empty() && href != "#" && !href.starts_with("javascript") {
                let rel_path = Self::extract_watch_path(anime_slug, href);
                if !data_id.is_empty() && !data_hash.is_empty() {
                    format!("{rel_path}|{data_id}|{data_play}|{data_hash}")
                } else {
                    rel_path
                }
            } else if !data_id.is_empty() && !data_hash.is_empty() {
                format!("{anime_slug}/xem-phim.html|{data_id}|{data_play}|{data_hash}")
            } else {
                continue;
            };

            let number = parse_episode_number(&name, (idx + 1) as f32);

            episodes.push(Episode {
                id: ep_id,
                name,
                slug: ep_slug,
                number,
            });
        }

        episodes
    }

    fn extract_episode_file_slug(href: &str) -> Option<String> {
        let path = if href.starts_with("http://") || href.starts_with("https://") {
            Url::parse(href).ok()?.path().to_string()
        } else {
            href.to_string()
        };
        path.split('/')
            .rfind(|s| !s.is_empty())
            .map(|s| s.trim_end_matches(".html").to_string())
    }

    fn extract_watch_path(anime_slug: &str, href: &str) -> String {
        let path = if href.starts_with("http://") || href.starts_with("https://") {
            Url::parse(href)
                .ok()
                .map(|u| u.path().to_string())
                .unwrap_or_else(|| href.to_string())
        } else {
            href.to_string()
        };
        let trimmed = path.trim_start_matches('/');
        if let Some(rest) = trimmed.strip_prefix("phim/") {
            return rest.to_string();
        }
        format!("{anime_slug}/{}", trimmed.trim_end_matches('/'))
    }

    async fn resolve_player_v135_from_html(
        &self,
        base_url: &str,
        episode_html: &str,
    ) -> CoreResult<Option<(String, String)>> {
        let player_re = Regex::new(r#"PLAYER_DATA[^\n]*?"link"\s*:\s*"(https?:[^"]+)""#)
            .map_err(|e| CoreError::Parse(format!("Regex PLAYER_DATA lỗi: {e}")))?;

        let Some(caps) = player_re.captures(episode_html) else {
            return Ok(None);
        };
        let Some(m) = caps.get(1) else {
            return Ok(None);
        };
        let player_url_str = m.as_str().replace("\\/", "/");
        let player_url = Url::parse(&player_url_str)
            .map_err(|e| CoreError::Parse(format!("URL player không hợp lệ: {e}")))?;

        let player_fetched = self
            .net
            .get_text_with_retry(&player_url_str, Some(base_url), None)
            .await?;
        if !(200..300).contains(&player_fetched.status) {
            return Ok(None);
        }

        let id_re = Regex::new(r#"const\s+id\s*=\s*"([^"]+)""#)
            .map_err(|e| CoreError::Parse(format!("Regex id lỗi: {e}")))?;
        let token_re = Regex::new(r#"const\s+avsToken\s*=\s*"([^"]+)""#)
            .map_err(|e| CoreError::Parse(format!("Regex token lỗi: {e}")))?;

        let (Some(id_cap), Some(tok_cap)) = (
            id_re.captures(&player_fetched.body),
            token_re.captures(&player_fetched.body),
        ) else {
            return Ok(None);
        };
        let (Some(vid), Some(avs_token)) = (id_cap.get(1), tok_cap.get(1)) else {
            return Ok(None);
        };

        let player_origin = origin_string(&player_url);
        let playlist_url = format!(
            "{player_origin}/playlist/{}/playlist.m3u8?token={}",
            vid.as_str(),
            avs_token.as_str()
        );

        let pl_fetched = self
            .net
            .get_text_with_retry(&playlist_url, Some(&player_url_str), None)
            .await?;
        if !(200..300).contains(&pl_fetched.status) {
            return Ok(None);
        }

        let envelope = extract_playlist_envelope(&pl_fetched.headers);
        let decrypted = decrypt_v135_playlist(
            &pl_fetched.body,
            &envelope,
            avs_token.as_str(),
            &player_origin,
        )?;

        Ok(Some((playlist_url, decrypted)))
    }

    async fn fetch_backup_servers_ajax(
        &self,
        base_url: &str,
        ep_url: &str,
        episode_numeric_id: &str,
    ) -> Vec<DiscoveredServer> {
        if episode_numeric_id.trim().is_empty() {
            return Vec::new();
        }
        let ajax_url = format!("{}/ajax/player", base_url.trim_end_matches('/'));
        let Ok(resp) = self
            .net
            .post_form_with_retry(
                &ajax_url,
                &[("episodeId", episode_numeric_id), ("backup", "1")],
                Some(ep_url),
            )
            .await
        else {
            return Vec::new();
        };

        #[derive(Deserialize)]
        struct BackupHtmlResp {
            #[serde(default)]
            html: String,
        }

        let Ok(parsed) = serde_json::from_str::<BackupHtmlResp>(&resp.body) else {
            return Vec::new();
        };
        parse_backup_anchor_html(&parsed.html, episode_numeric_id)
    }

    async fn resolve_ajax_player(
        &self,
        base_url: &str,
        ep_url: &str,
        ep_id: &str,
        play: &str,
        hash: &str,
        sv: &str,
    ) -> CoreResult<(String, Option<String>, StreamFormat)> {
        let ajax_url = format!("{}/ajax/player", base_url.trim_end_matches('/'));
        let resp = self
            .net
            .post_form_with_retry(
                &ajax_url,
                &[
                    ("id", ep_id),
                    ("play", play),
                    ("link", hash),
                    ("sv", sv),
                    ("backuplinks", "1"),
                ],
                Some(ep_url),
            )
            .await?;

        Self::check_not_blocked(&resp)?;

        let parsed: AjaxPlayerResponse = serde_json::from_str(&resp.body).map_err(|e| {
            CoreError::Parse(format!("Phản hồi /ajax/player không phải JSON hợp lệ: {e}"))
        })?;

        match parsed.link {
            Some(AjaxLinkField::Single(iframe_or_url)) => {
                let clean = iframe_or_url.replace("\\/", "/");
                let play_tech = parsed.play_tech.as_deref().unwrap_or("");
                let is_iframe_tech = play_tech.eq_ignore_ascii_case("iframe")
                    || play_tech.eq_ignore_ascii_case("embed");

                if is_iframe_tech && clean.starts_with("http") {
                    // Thử giải mã trực tiếp sang .m3u8 nếu player trang con không bật Cloudflare challenge
                    let fake_html = format!(r#"PLAYER_DATA = {{"link":"{clean}"}}"#);
                    if let Ok(Some((pl_url, raw_m3u8))) = self
                        .resolve_player_v135_from_html(base_url, &fake_html)
                        .await
                    {
                        return Ok((pl_url, Some(raw_m3u8), StreamFormat::Hls));
                    }
                    // Nếu player dùng WebView Crypto / Cloudflare browser check (như stream.googleapiscdn.com / abyssplayer),
                    // trả về chế độ Iframe để nhúng phát mượt trực tiếp trong Chromium WebView của App!
                    return Ok((clean, None, StreamFormat::Iframe));
                }

                let full_url = Self::normalize_url(base_url, &clean);
                let fmt = if full_url.contains(".mp4") {
                    StreamFormat::Mp4
                } else if full_url.contains(".m3u8") {
                    StreamFormat::Hls
                } else {
                    StreamFormat::Iframe
                };
                Ok((full_url, None, fmt))
            }
            Some(AjaxLinkField::List(items)) => {
                let first = items.into_iter().next().ok_or_else(|| {
                    CoreError::StreamExtraction("Danh sách link trong /ajax/player rỗng".into())
                })?;

                if first.file.starts_with("http://")
                    || first.file.starts_with("https://")
                    || first.file.starts_with("//")
                {
                    let full = Self::normalize_url(base_url, &first.file);
                    let is_mp4 = first
                        .kind
                        .as_deref()
                        .map(|t| t.eq_ignore_ascii_case("mp4"))
                        .unwrap_or_else(|| full.contains(".mp4") && !full.contains(".m3u8"));
                    let fmt = if is_mp4 {
                        StreamFormat::Mp4
                    } else {
                        StreamFormat::Hls
                    };
                    return Ok((full, None, fmt));
                }

                if first.file.trim_start().starts_with("#EXTM3U") {
                    return Ok((ajax_url, Some(first.file), StreamFormat::Hls));
                }

                // Thử giải mã định dạng cũ AES-256-CBC + raw deflate nếu server trả chuỗi mã hóa base64
                if let Some(m3u8) = try_decrypt_legacy_cbc_m3u8(&first.file, base_url) {
                    return Ok((ajax_url, Some(m3u8), StreamFormat::Hls));
                }

                Err(CoreError::StreamExtraction(
                    "Định dạng chuỗi mã hóa từ /ajax/player không thể giải mã trực tiếp".into(),
                ))
            }
            None => Err(CoreError::StreamExtraction(
                "Máy chủ không trả về trường link cho tập này".into(),
            )),
        }
    }
}

#[derive(Debug, Deserialize)]
struct AjaxPlayerResponse {
    link: Option<AjaxLinkField>,
    #[serde(rename = "playTech")]
    play_tech: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum AjaxLinkField {
    List(Vec<AjaxLinkItem>),
    Single(String),
}

#[derive(Debug, Deserialize)]
struct AjaxLinkItem {
    file: String,
    #[serde(rename = "type")]
    kind: Option<String>,
}

impl Provider for AvsProvider {
    fn id(&self) -> &'static str {
        "avs"
    }

    fn name(&self) -> &'static str {
        "AnimeVietSub"
    }

    fn fetch_home<'a>(&'a self, base_url: &'a str) -> BoxFuture<'a, CoreResult<ProviderHome>> {
        Box::pin(async move {
            let url = format!("{}/", base_url.trim_end_matches('/'));
            let fetched = self.net.get_text_with_retry(&url, Some(&url), None).await?;
            Self::check_not_blocked(&fetched)?;
            Ok(Self::parse_home_html(base_url, &fetched.body))
        })
    }

    fn search<'a>(
        &'a self,
        base_url: &'a str,
        query: &'a str,
        page: u32,
    ) -> BoxFuture<'a, CoreResult<Vec<AnimeItem>>> {
        Box::pin(async move {
            let clean_q = query.trim();
            if clean_q.is_empty() {
                return Ok(Vec::new());
            }

            let safe_page = page.max(1);
            let encoded = urlencoding::encode(clean_q);
            let search_url = if safe_page == 1 {
                format!("{}/tim-kiem/{encoded}/", base_url.trim_end_matches('/'))
            } else {
                format!(
                    "{}/tim-kiem/{encoded}/trang-{safe_page}.html",
                    base_url.trim_end_matches('/')
                )
            };

            if let Ok(fetched) = self
                .net
                .get_text_with_retry(&search_url, Some(base_url), None)
                .await
            {
                Self::check_not_blocked(&fetched)?;
                let doc = Html::parse_document(&fetched.body);
                let cards = Self::collect_cards(&doc, base_url, ".MovieList .TPostMv");
                if !cards.is_empty() || safe_page > 1 {
                    return Ok(cards);
                }
            }

            // Fallback nhanh qua /ajax/suggest cho trang 1
            let suggest_url = format!("{}/ajax/suggest", base_url.trim_end_matches('/'));
            let suggest_resp = self
                .net
                .post_form_with_retry(
                    &suggest_url,
                    &[("ajaxSearch", "1"), ("keysearch", clean_q)],
                    Some(base_url),
                )
                .await?;
            Self::check_not_blocked(&suggest_resp)?;
            Ok(Self::parse_suggest_html(base_url, &suggest_resp.body))
        })
    }

    fn fetch_detail<'a>(
        &'a self,
        base_url: &'a str,
        anime_id: &'a str,
    ) -> BoxFuture<'a, CoreResult<AnimeDetail>> {
        Box::pin(async move {
            let slug = Self::extract_anime_slug(anime_id).ok_or_else(|| {
                CoreError::InvalidInput(format!("ID phim không hợp lệ: {anime_id}"))
            })?;

            let detail_url = format!("{}/phim/{slug}/", base_url.trim_end_matches('/'));
            let detail_fetched = self
                .net
                .get_text_with_retry(&detail_url, Some(base_url), None)
                .await?;
            Self::check_not_blocked(&detail_fetched)?;

            let watch_url = format!(
                "{}/phim/{slug}/xem-phim.html",
                base_url.trim_end_matches('/')
            );
            let watch_fetched = self
                .net
                .get_text_with_retry(&watch_url, Some(&detail_url), None)
                .await
                .ok()
                .filter(|f| (200..300).contains(&f.status));

            Self::parse_detail_and_episodes(
                base_url,
                &slug,
                &detail_fetched.body,
                watch_fetched.as_ref().map(|f| f.body.as_str()),
            )
        })
    }

    fn fetch_stream<'a>(
        &'a self,
        base_url: &'a str,
        ep_id: &'a str,
        server_id: Option<&'a str>,
    ) -> BoxFuture<'a, CoreResult<StreamSource>> {
        Box::pin(async move {
            // Tách ep_id dạng "anime-slug/tap-01.html|data_id|data_play|data_hash"
            let parts: Vec<&str> = ep_id.splitn(4, '|').collect();
            let rel_path = parts
                .first()
                .copied()
                .unwrap_or(ep_id)
                .trim_start_matches('/');
            let fallback_data_id = parts.get(1).copied().unwrap_or("");
            let fallback_play = parts.get(2).copied().unwrap_or("api");
            let fallback_hash = parts.get(3).copied().unwrap_or("");

            let ep_url = if rel_path.starts_with("http://") || rel_path.starts_with("https://") {
                rel_path.to_string()
            } else if rel_path.starts_with("phim/") {
                format!("{}/{rel_path}", base_url.trim_end_matches('/'))
            } else {
                format!("{}/phim/{rel_path}", base_url.trim_end_matches('/'))
            };

            let ep_fetched = self
                .net
                .get_text_with_retry(&ep_url, Some(base_url), None)
                .await?;
            Self::check_not_blocked(&ep_fetched)?;

            // Lấy episodeID số thực tế từ trang (vd: filmInfo.episodeID = parseInt('115966')) nếu chưa có
            let detected_ep_num_id = if !fallback_data_id.is_empty() {
                fallback_data_id.to_string()
            } else {
                Regex::new(r#"filmInfo\.episodeID\s*=\s*parseInt\(['"](\d+)['"]\)"#)
                    .ok()
                    .and_then(|re| re.captures(&ep_fetched.body))
                    .and_then(|c| c.get(1).map(|m| m.as_str().to_string()))
                    .unwrap_or_default()
            };

            // 1. Gọi LoadLinksBackup (POST /ajax/player episodeId=...&backup=1) để lấy đủ DU, DU #2, HDX(ADS)
            let mut discovered_servers = self
                .fetch_backup_servers_ajax(base_url, &ep_url, &detected_ep_num_id)
                .await;
            if discovered_servers.is_empty() {
                discovered_servers = discover_episode_servers(
                    &ep_fetched.body,
                    &detected_ep_num_id,
                    fallback_play,
                    fallback_hash,
                );
            }

            let chosen_idx = if let Some(req_srv) = server_id {
                discovered_servers
                    .iter()
                    .position(|s| s.id.eq_ignore_ascii_case(req_srv))
                    .unwrap_or(0)
            } else {
                0
            };

            let mut server_options: Vec<ServerOption> = discovered_servers
                .iter()
                .enumerate()
                .map(|(idx, s)| ServerOption {
                    id: s.id.clone(),
                    name: s.name.clone(),
                    is_active: idx == chosen_idx,
                })
                .collect();

            if server_options.is_empty() {
                server_options.push(ServerOption {
                    id: "auto".to_string(),
                    name: "DU".to_string(),
                    is_active: true,
                });
            }

            let mut headers = HashMap::new();
            headers.insert(
                "Referer".to_string(),
                format!("{}/", base_url.trim_end_matches('/')),
            );

            // 2. Nếu người dùng đang chọn server mặc định (DU / đầu tiên), ưu tiên đọc PLAYER_DATA có sẵn trên trang
            let is_default_server =
                server_id.is_none() || server_id == Some("auto") || chosen_idx == 0;

            if is_default_server {
                if let Ok(Some((pl_url, raw_m3u8))) = self
                    .resolve_player_v135_from_html(base_url, &ep_fetched.body)
                    .await
                {
                    return Ok(StreamSource {
                        url: pl_url,
                        raw_m3u8: Some(raw_m3u8),
                        headers,
                        format: StreamFormat::Hls,
                        servers: server_options,
                    });
                }

                // Nếu trang có sẵn PLAYER_DATA playTech="iframe" (stream.googleapiscdn.com), phát thẳng qua WebView Iframe
                if let Some(inline_iframe) = extract_inline_player_iframe_url(&ep_fetched.body) {
                    return Ok(StreamSource {
                        url: inline_iframe,
                        raw_m3u8: None,
                        headers,
                        format: StreamFormat::Iframe,
                        servers: server_options,
                    });
                }
            }

            // 3. Gọi /ajax/player với server đã chọn (ví dụ khi bấm sang DU #2 có sv=2 hoặc HDX(ADS) embed)
            if let Some(chosen) = discovered_servers.get(chosen_idx) {
                if !chosen.data_id.is_empty() && !chosen.hash.is_empty() {
                    if let Ok((stream_url, raw_m3u8, format)) = self
                        .resolve_ajax_player(
                            base_url,
                            &ep_url,
                            &chosen.data_id,
                            &chosen.play,
                            &chosen.hash,
                            &chosen.sv,
                        )
                        .await
                    {
                        return Ok(StreamSource {
                            url: stream_url,
                            raw_m3u8,
                            headers,
                            format,
                            servers: server_options,
                        });
                    }
                }
            }

            // 3. Fallback quét link .m3u8 trực tiếp trong source HTML
            if let Ok(m3u8_re) = Regex::new(r#"(https?://[^\s"'<>\\]+\.m3u8[^\s"'<>\\]*)"#) {
                if let Some(cap) = m3u8_re.captures(&ep_fetched.body) {
                    if let Some(m) = cap.get(1) {
                        return Ok(StreamSource {
                            url: m.as_str().replace("\\/", "/"),
                            raw_m3u8: None,
                            headers,
                            format: StreamFormat::Hls,
                            servers: server_options,
                        });
                    }
                }
            }

            Err(CoreError::StreamExtraction(
                "Không tìm thấy luồng HLS/MP4 hợp lệ trên trang tập phim".into(),
            ))
        })
    }
}

#[derive(Debug, Clone)]
struct DiscoveredServer {
    id: String,
    name: String,
    data_id: String,
    play: String,
    hash: String,
    sv: String,
}

fn extract_inline_player_iframe_url(html: &str) -> Option<String> {
    let re = Regex::new(r#"PLAYER_DATA[^\n]*?"link"\s*:\s*"(https?:[^"]+)""#).ok()?;
    let caps = re.captures(html)?;
    let raw = caps.get(1)?.as_str().replace("\\/", "/");
    if raw.starts_with("http://") || raw.starts_with("https://") {
        Some(raw)
    } else {
        None
    }
}

fn parse_backup_anchor_html(fragment_html: &str, fallback_data_id: &str) -> Vec<DiscoveredServer> {
    let doc = Html::parse_fragment(fragment_html);
    let Ok(a_sel) = Selector::parse("a[data-href], a[data-hash]") else {
        return Vec::new();
    };
    let mut list = Vec::new();
    for (i, a) in doc.select(&a_sel).enumerate() {
        let data_id = a
            .value()
            .attr("data-id")
            .unwrap_or(fallback_data_id)
            .trim()
            .to_string();
        let play = a
            .value()
            .attr("data-play")
            .unwrap_or("api")
            .trim()
            .to_string();
        let sv = a.value().attr("data-sv").unwrap_or("0").trim().to_string();
        let hash = a
            .value()
            .attr("data-hash")
            .or_else(|| a.value().attr("data-href"))
            .unwrap_or_default()
            .trim()
            .to_string();
        let label = a.text().collect::<String>().trim().to_string();
        let name = if label.is_empty() {
            format!("Server {}", i + 1)
        } else {
            label
        };
        if !hash.is_empty() {
            list.push(DiscoveredServer {
                id: format!("srv_{i}_{play}_{sv}"),
                name,
                data_id,
                play,
                hash,
                sv,
            });
        }
    }
    list
}

fn discover_episode_servers(
    html: &str,
    fallback_data_id: &str,
    fallback_play: &str,
    fallback_hash: &str,
) -> Vec<DiscoveredServer> {
    let doc = Html::parse_document(html);
    let mut list = Vec::new();

    if let Ok(backup_sel) =
        Selector::parse("#links-backup a[data-href], #links-backup a[data-hash]")
    {
        for (i, a) in doc.select(&backup_sel).enumerate() {
            let data_id = a
                .value()
                .attr("data-id")
                .unwrap_or(fallback_data_id)
                .trim()
                .to_string();
            let play = a
                .value()
                .attr("data-play")
                .unwrap_or("api")
                .trim()
                .to_string();
            let sv = a.value().attr("data-sv").unwrap_or("0").trim().to_string();
            let hash = a
                .value()
                .attr("data-hash")
                .or_else(|| a.value().attr("data-href"))
                .unwrap_or_default()
                .trim()
                .to_string();
            let label = a.text().collect::<String>().trim().to_string();
            let name = if label.is_empty() {
                format!("Server {}", i + 1)
            } else {
                label
            };
            if !hash.is_empty() {
                list.push(DiscoveredServer {
                    id: format!("srv_{i}_{play}_{sv}"),
                    name,
                    data_id,
                    play,
                    hash,
                    sv,
                });
            }
        }
    }

    if list.is_empty() && !fallback_data_id.is_empty() && !fallback_hash.is_empty() {
        list.push(DiscoveredServer {
            id: format!("srv_0_{fallback_play}_0"),
            name: "DU".to_string(),
            data_id: fallback_data_id.to_string(),
            play: fallback_play.to_string(),
            hash: fallback_hash.to_string(),
            sv: "0".to_string(),
        });
    }

    list
}

fn parse_episode_number(name: &str, fallback: f32) -> f32 {
    let cleaned: String = name
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    cleaned.parse::<f32>().unwrap_or(fallback)
}

// =============================================================================
// BỘ GIẢI MÃ PLAYLIST & SEGMENT URL ANIMEVIETSUB (100% PURE RUST)
// =============================================================================

#[derive(Debug, Clone, Deserialize, Default)]
pub struct PlaylistEnvelope {
    #[serde(default)]
    pub cn: String,
    #[serde(default)]
    pub sk: String,
    #[serde(default)]
    pub ts: String,
    #[serde(default)]
    pub uid: String,
}

pub fn extract_playlist_envelope(headers: &HeaderMap) -> PlaylistEnvelope {
    if let Some(raw_env) = headers.get("x-envelope").and_then(|v| v.to_str().ok()) {
        if let Ok(parsed) = parse_binary_envelope(raw_env) {
            return parsed;
        }
    }

    let uid_raw = headers
        .get("x-proxy-digest")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("anon");
    let uid = urlencoding::decode(uid_raw)
        .map(|c| c.into_owned())
        .unwrap_or_else(|_| uid_raw.to_string());
    let ts = headers
        .get("x-request-trace")
        .and_then(|v| v.to_str().ok())
        .filter(|s| !s.is_empty())
        .unwrap_or("0")
        .to_string();
    let cn = headers
        .get("x-edge-tag")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let sk = headers
        .get("x-cache-node")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string();

    PlaylistEnvelope { cn, sk, ts, uid }
}

pub fn parse_binary_envelope(raw_b64: &str) -> CoreResult<PlaylistEnvelope> {
    let bytes = decode_b64_flexible(raw_b64)?;
    if bytes.len() < 11 {
        return Err(CoreError::Decryption("X-Envelope quá ngắn".into()));
    }
    // Magic "USDK" (0x55 0x53 0x44 0x4B), version 1
    if &bytes[0..4] != b"USDK" || bytes[4] != 1 {
        return Err(CoreError::Decryption(
            "X-Envelope sai magic hoặc version".into(),
        ));
    }
    let payload_len = ((bytes[5] as usize) << 8) | (bytes[6] as usize);
    if bytes.len() < 7 + payload_len + 4 {
        return Err(CoreError::Decryption("X-Envelope bị cắt cụt".into()));
    }
    let payload = &bytes[7..7 + payload_len];
    let crc_offset = 7 + payload_len;
    let stored_crc = u32::from_be_bytes([
        bytes[crc_offset],
        bytes[crc_offset + 1],
        bytes[crc_offset + 2],
        bytes[crc_offset + 3],
    ]);
    let actual_crc = crc32fast::hash(payload);
    if stored_crc != actual_crc {
        return Err(CoreError::Decryption(
            "X-Envelope sai mã kiểm tra CRC32".into(),
        ));
    }
    serde_json::from_slice(payload)
        .map_err(|e| CoreError::Decryption(format!("Lỗi JSON trong X-Envelope: {e}")))
}

pub fn decrypt_v135_playlist(
    raw_playlist: &str,
    envelope: &PlaylistEnvelope,
    token: &str,
    origin_host: &str,
) -> CoreResult<String> {
    let enc_pl_re = Regex::new(r"[?&]_c=\d+")
        .map_err(|e| CoreError::Decryption(format!("Regex _c lỗi: {e}")))?;
    let key_seg_re = Regex::new(r"[?&]_t=([^&\s]+)")
        .map_err(|e| CoreError::Decryption(format!("Regex _t lỗi: {e}")))?;
    let enc_seg_re = Regex::new(r"(?i)/hls/([0-9a-f]{24})\.ts")
        .map_err(|e| CoreError::Decryption(format!("Regex segment lỗi: {e}")))?;

    let is_encrypted = raw_playlist
        .lines()
        .find(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .map(|first_uri| enc_pl_re.is_match(first_uri))
        .unwrap_or(false);

    if !is_encrypted || envelope.cn.is_empty() || envelope.sk.is_empty() {
        return Ok(raw_playlist.to_string());
    }

    let ts = if envelope.ts.is_empty() {
        "0"
    } else {
        envelope.ts.as_str()
    };
    let uid = if envelope.uid.is_empty() {
        "anon"
    } else {
        envelope.uid.as_str()
    };

    let mut metadata_lines = Vec::new();
    let mut encrypted_tokens = Vec::new();

    for line in raw_playlist.lines() {
        let trimmed = line.trim();
        if line.starts_with('#') || trimmed.is_empty() {
            if !line.starts_with("#EXTINF:")
                && !line.starts_with("#EXT-X-ENDLIST")
                && !line.starts_with("#EXT-X-KEY")
            {
                metadata_lines.push(line.to_string());
            }
            continue;
        }
        if let Some(cap) = key_seg_re.captures(line) {
            if let Some(m) = cap.get(1) {
                encrypted_tokens.push(m.as_str());
            }
        }
    }

    let bundled = encrypted_tokens.join("");
    if bundled.is_empty() {
        return Ok(raw_playlist.to_string());
    }

    let unshuffled = preprocess_ciphertext(&bundled, &envelope.sk);
    let decrypted_body = decrypt_playlist_body(&unshuffled, &envelope.cn, &envelope.sk, uid, ts)?;

    let mut final_lines = metadata_lines;
    for line in decrypted_body.lines() {
        let trimmed = line.trim();
        if line.starts_with('#') || trimmed.is_empty() {
            final_lines.push(line.to_string());
            continue;
        }
        let abs_line = if trimmed.starts_with('/') {
            format!("{}{trimmed}", origin_host.trim_end_matches('/'))
        } else {
            trimmed.to_string()
        };

        if enc_seg_re.is_match(&abs_line) {
            let real_seg_url = decrypt_segment_url(&abs_line, token, &enc_seg_re)?;
            final_lines.push(real_seg_url);
        } else {
            final_lines.push(abs_line);
        }
    }

    Ok(final_lines.join("\n"))
}

fn decrypt_playlist_body(
    ciphertext: &str,
    cn: &str,
    sk: &str,
    uid: &str,
    ts: &str,
) -> CoreResult<String> {
    let cn_bytes = decode_b64_flexible(cn)?;
    if cn_bytes.len() < 12 {
        return Err(CoreError::Decryption(
            "cn_bytes ngắn hơn 12 byte nonce".into(),
        ));
    }

    let mut mac = <HmacSha256 as Mac>::new_from_slice(&cn_bytes)
        .map_err(|e| CoreError::Decryption(format!("HMAC init lỗi: {e}")))?;
    mac.update(format!("{uid}:{ts}:{sk}:0").as_bytes());
    let key_bytes = mac.finalize().into_bytes();

    let cipher = Aes256Gcm::new_from_slice(&key_bytes)
        .map_err(|e| CoreError::Decryption(format!("AES-256-GCM init lỗi: {e}")))?;
    let nonce = Nonce::from_slice(&cn_bytes[..12]);
    let cipher_bytes = decode_b64_flexible(ciphertext)?;

    let decrypted = cipher
        .decrypt(nonce, cipher_bytes.as_ref())
        .map_err(|_| CoreError::Decryption("Giải mã AES-256-GCM playlist thất bại".into()))?;

    let unwrapped = permute_and_xor(&decrypted, sk, ts);
    String::from_utf8(unwrapped)
        .map_err(|e| CoreError::Decryption(format!("Playlist giải mã không phải UTF-8: {e}")))
}

pub fn decrypt_segment_url(input_url: &str, token: &str, seg_re: &Regex) -> CoreResult<String> {
    let master_key = extract_session_id_from_jwt(token).ok_or_else(|| {
        CoreError::Decryption("Không trích xuất được session key từ avsToken".into())
    })?;

    let parsed = Url::parse(input_url)
        .map_err(|e| CoreError::Decryption(format!("Segment URL lỗi ({input_url}): {e}")))?;

    let file_id = seg_re
        .captures(parsed.path())
        .and_then(|c| c.get(1).map(|m| m.as_str()))
        .ok_or_else(|| CoreError::Decryption(format!("Thiếu file_id trong {input_url}")))?;

    let mut counter_val: u64 = 0;
    let mut enc_param = String::new();
    for (k, v) in parsed.query_pairs() {
        if k == "i" {
            counter_val = v.parse::<u64>().unwrap_or(0);
        } else if k == "e" {
            enc_param = v.into_owned();
        }
    }
    if enc_param.is_empty() {
        return Err(CoreError::Decryption(format!(
            "Thiếu tham số e trong {input_url}"
        )));
    }

    let mut mac = <HmacSha256 as Mac>::new_from_slice(master_key.as_bytes())
        .map_err(|e| CoreError::Decryption(format!("HMAC segment lỗi: {e}")))?;
    mac.update(format!("url-cipher|{file_id}").as_bytes());
    let aes_key = mac.finalize().into_bytes();

    let mut iv = [0u8; 16];
    let c32 = counter_val as u32;
    iv[12..16].copy_from_slice(&c32.to_be_bytes());

    let mut buf = decode_b64_flexible(&enc_param)?;
    let mut ctr_cipher = Aes256Ctr::new(&aes_key, (&iv).into());
    ctr_cipher.apply_keystream(&mut buf);

    String::from_utf8(buf)
        .map_err(|e| CoreError::Decryption(format!("Segment URL sau giải mã không hợp lệ: {e}")))
}

fn extract_session_id_from_jwt(token: &str) -> Option<String> {
    let mut parts = token.split('.');
    let _header = parts.next()?;
    let payload_b64 = parts.next()?;
    let _sig = parts.next()?;
    if parts.next().is_some() {
        return None;
    }

    let decoded = decode_b64_flexible(payload_b64).ok()?;
    let val: serde_json::Value = serde_json::from_slice(&decoded).ok()?;
    let jti = val.get("jti")?.as_str()?;
    Some(
        jti.chars()
            .enumerate()
            .filter_map(|(idx, ch)| if idx % 2 == 1 { Some(ch) } else { None })
            .collect(),
    )
}

fn preprocess_ciphertext(payload: &str, key: &str) -> String {
    let prefix = if key.len() > 8 { &key[..8] } else { key };
    let hex_part: String = prefix
        .chars()
        .take_while(|c| c.is_ascii_hexdigit())
        .collect();
    let mut seed = u32::from_str_radix(&hex_part, 16).unwrap_or(0);

    let mut chars: Vec<char> = payload.chars().collect();
    let len = chars.len();
    if len <= 1 {
        return payload.to_string();
    }

    let mut swaps = Vec::with_capacity(len - 1);
    for i in (1..len).rev() {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let b = (seed % ((i + 1) as u32)) as usize;
        swaps.push((i, b));
    }

    for (a, b) in swaps.into_iter().rev() {
        chars.swap(a, b);
    }
    chars.into_iter().collect()
}

fn permute_and_xor(buffer: &[u8], perm_key: &str, salt: &str) -> Vec<u8> {
    let n = buffer.len();
    let mut output = vec![0u8; n];
    if n == 0 {
        return output;
    }

    let seed_str = format!("{perm_key}|{salt}");
    let mut state: u32 = 0x811c_9dc5;
    for &b in seed_str.as_bytes() {
        state ^= b as u32;
        state = state.wrapping_mul(0x0100_0193);
    }
    if state == 0 {
        state = 1;
    }

    let mut next_rng = || -> u32 {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state
    };

    let mut perm: Vec<usize> = (0..n).collect();
    for i in (1..n).rev() {
        let j = (next_rng() as usize) % (i + 1);
        perm.swap(i, j);
    }

    let mut rand32: u32 = 0;
    for (i, &byte) in buffer.iter().enumerate() {
        if (i & 3) == 0 {
            rand32 = next_rng();
        }
        let key_byte = ((rand32 >> (8 * (i & 3))) & 0xff) as u8;
        output[perm[i]] = byte ^ key_byte;
    }
    output
}

fn try_decrypt_legacy_cbc_m3u8(cipher_b64: &str, base_url: &str) -> Option<String> {
    use cbc::cipher::{block_padding::Pkcs7, BlockDecryptMut};
    type Aes256CbcDec = cbc::Decryptor<Aes256>;

    let raw = decode_b64_flexible(cipher_b64.trim()).ok()?;
    if raw.len() <= 16 {
        return None;
    }
    let host = Url::parse(base_url).ok()?.host_str()?.to_string();
    let shifted: String = host
        .chars()
        .map(|c| char::from_u32((c as u32) + 10).unwrap_or(c))
        .collect();

    let candidate_seeds = [shifted.as_bytes().to_vec(), b"dm5_animevsub".to_vec()];

    for seed in candidate_seeds {
        let key = Sha256::digest(&seed);
        let (iv, body) = raw.split_at(16);
        let mut buf = body.to_vec();
        if let Some(dec) = Aes256CbcDec::new_from_slices(&key, iv)
            .ok()
            .and_then(|d| d.decrypt_padded_mut::<Pkcs7>(&mut buf).ok())
        {
            let mut inflated = String::new();
            let mut decoder = flate2::read::DeflateDecoder::new(dec);
            if decoder.read_to_string(&mut inflated).is_ok() && inflated.contains("#EXTM3U") {
                return Some(inflated);
            }
        }
    }
    None
}

pub fn decode_b64_flexible(input: &str) -> CoreResult<Vec<u8>> {
    let trimmed = input.trim();
    if let Ok(b) = B64_URL_NO_PAD.decode(trimmed.trim_end_matches('=')) {
        return Ok(b);
    }
    let mut normalized = trimmed.replace('-', "+").replace('_', "/");
    match normalized.len() % 4 {
        2 => normalized.push_str("=="),
        3 => normalized.push('='),
        _ => {}
    }
    B64_STD
        .decode(&normalized)
        .map_err(|e| CoreError::Decryption(format!("Base64 không hợp lệ: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_home_and_detail_html() {
        let sample_home = r#"
        <html><body>
          <div class="MovieListSldCn">
            <article class="TPostMv">
              <a href="/phim/frieren-a5001/">
                <img src="//cdn.example.com/frieren.jpg" />
                <h2 class="Title">Sousou no Frieren</h2>
                <span class="mli-eps"><i>28</i></span>
                <span class="anime-avg-user-rating">9.6</span>
                <span class="AAIco-date_range">2024</span>
              </a>
            </article>
          </div>
          <div id="single-home">
            <article class="TPostMv">
              <a href="https://animevietsub.zone/phim/one-piece-a1/">
                <img src="/uploads/op.jpg" />
                <h2 class="Title">Đảo Hải Tặc</h2>
                <span class="mli-eps"><i>TẤT</i></span>
              </a>
            </article>
          </div>
        </body></html>
        "#;

        let home = AvsProvider::parse_home_html("https://animevietsub.zone", sample_home);
        assert_eq!(home.banner.len(), 1);
        assert_eq!(home.banner[0].id, "frieren-a5001");
        assert_eq!(home.banner[0].rating, Some(9.6));
        assert_eq!(home.recent.len(), 1);
        assert_eq!(home.recent[0].id, "one-piece-a1");
        assert_eq!(home.recent[0].latest_ep.as_deref(), Some("Full"));

        let sample_detail = r#"
        <html><body>
          <ul class="breadcrumb"><li><a>Home</a></li><li><a>Phiêu Lưu</a></li><li><a>Fantasy</a></li><li><a>Frieren</a></li></ul>
          <article class="TPost">
            <h1 class="Title">Sousou no Frieren</h1>
            <h2 class="SubTitle">Frieren: Beyond Journey's End</h2>
            <div class="Image"><img src="https://cdn.example.com/poster.jpg" /></div>
            <div class="Description">Hành trình sau khi đánh bại Ma Vương.</div>
            <div id="average_score">9.7</div>
            <div class="mvici-left"><ul class="InfoList"><li><strong>Trạng thái:</strong> Hoàn tất (28/28)</li></ul></div>
          </article>
        </body></html>
        "#;

        let sample_watch = r#"
        <html><body>
          <div id="list-server">
            <ul class="list-episode">
              <li class="episode"><a href="/phim/frieren-a5001/tap-01-90001.html" data-id="90001" data-play="api" data-hash="hash1">01</a></li>
              <li class="episode"><a href="/phim/frieren-a5001/tap-02-90002.html" data-id="90002" data-play="api" data-hash="hash2">02</a></li>
            </ul>
          </div>
        </body></html>
        "#;

        let detail = AvsProvider::parse_detail_and_episodes(
            "https://animevietsub.zone",
            "frieren-a5001",
            sample_detail,
            Some(sample_watch),
        )
        .unwrap();
        assert_eq!(detail.title, "Sousou no Frieren");
        assert_eq!(detail.genres, vec!["Phiêu Lưu", "Fantasy"]);
        assert_eq!(detail.status.as_deref(), Some("Hoàn tất (28/28)"));
        assert_eq!(detail.episodes.len(), 2);
        assert_eq!(detail.episodes[0].number, 1.0);
    }

    #[test]
    fn test_usdk_binary_envelope_roundtrip() {
        let json = br#"{"cn":"abcdefghijkl","sk":"1a2b3c4d","ts":"1700000000","uid":"anon"}"#;
        let crc = crc32fast::hash(json);
        let len = json.len() as u16;
        let mut raw = Vec::new();
        raw.extend_from_slice(b"USDK");
        raw.push(1);
        raw.extend_from_slice(&len.to_be_bytes());
        raw.extend_from_slice(json);
        raw.extend_from_slice(&crc.to_be_bytes());

        let encoded = B64_URL_NO_PAD.encode(&raw);
        let env = parse_binary_envelope(&encoded).unwrap();
        assert_eq!(env.sk, "1a2b3c4d");
        assert_eq!(env.uid, "anon");
    }
}

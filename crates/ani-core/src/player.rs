use crate::error::{CoreError, CoreResult};
use std::process::{Command, Stdio};

pub fn is_termux_env() -> bool {
    std::env::var("TERMUX_VERSION").is_ok()
        || std::env::var("PREFIX")
            .map(|p| p.contains("com.termux") || p.contains("ai.antigem"))
            .unwrap_or(false)
}

fn is_direct_media_stream(url: &str) -> bool {
    let lower = url.to_lowercase();
    lower.starts_with("http://127.0.0.1:")
        || lower.starts_with("http://localhost:")
        || lower.contains(".m3u8")
        || lower.contains(".mp4")
}

/// Khởi chạy trình phát ngoài theo môi trường và loại luồng (HLS/MP4 hoặc Web Iframe Player):
/// - Nếu là luồng HLS/MP4 (qua Local HLS Proxy `127.0.0.1` hoặc `.m3u8`/`.mp4`):
///   * Termux: mở `mpv-android` / `VLC` qua Android Intent `application/x-mpegURL`.
///   * PC (Linux / Windows / macOS): mở `mpv` (`--start=<position_sec>`), fallback sang `vlc`.
/// - Nếu là trình phát Web/Iframe độc lập (`stream.googleapiscdn.com` / `abyssplayer.com`):
///   * Termux: mở trực tiếp URL player không quảng cáo bằng trình duyệt qua `termux-open-url` / `am start VIEW`.
///   * PC: mở cửa sổ player gọn không thanh địa chỉ (`--app=<url>` với Edge/Chrome/Brave/Chromium),
///     fallback về trình duyệt mặc định (`start` / `xdg-open` / `open`).
pub fn launch_external_player(
    stream_url: &str,
    title: &str,
    position_sec: u64,
    preferred_android_pkg: &str,
) -> CoreResult<()> {
    let direct_media = is_direct_media_stream(stream_url);
    if is_termux_env() {
        if direct_media {
            return launch_media_on_termux(stream_url, title, preferred_android_pkg);
        }
        return launch_web_player_on_termux(stream_url);
    }

    if direct_media {
        launch_media_on_desktop(stream_url, title, position_sec)
    } else {
        launch_web_player_on_desktop(stream_url)
    }
}

fn launch_media_on_termux(proxy_url: &str, title: &str, preferred_pkg: &str) -> CoreResult<()> {
    let component = match preferred_pkg.trim() {
        "" | "auto" => None,
        "is.xyz.mpv" => Some("is.xyz.mpv/.MPVActivity"),
        "org.videolan.vlc" => Some("org.videolan.vlc/.gui.video.VideoPlayerActivity"),
        "com.mxtech.videoplayer.ad" => Some("com.mxtech.videoplayer.ad/.ActivityScreen"),
        other if other.contains('/') => Some(other),
        _ => None,
    };

    if let Some(comp) = component {
        let status = Command::new("am")
            .args([
                "start",
                "--user",
                "0",
                "-n",
                comp,
                "-a",
                "android.intent.action.VIEW",
                "-d",
                proxy_url,
                "--es",
                "title",
                title,
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();

        if let Ok(st) = status {
            if st.success() {
                return Ok(());
            }
        }
    }

    let fallback_status = Command::new("am")
        .args([
            "start",
            "--user",
            "0",
            "-a",
            "android.intent.action.VIEW",
            "-d",
            proxy_url,
            "-t",
            "application/x-mpegURL",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| {
            CoreError::Player(format!(
                "Không thể gọi lệnh `am start` trên Termux (hãy cài mpv-android hoặc VLC): {e}"
            ))
        })?;

    if fallback_status.success() {
        Ok(())
    } else {
        Err(CoreError::Player(
            "Android Intent `am start` trả về mã lỗi — hãy kiểm tra đã cài mpv-android hoặc VLC chưa"
                .to_string(),
        ))
    }
}

fn launch_web_player_on_termux(player_url: &str) -> CoreResult<()> {
    if let Ok(st) = Command::new("termux-open-url")
        .arg(player_url)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
    {
        if st.success() {
            return Ok(());
        }
    }

    let status = Command::new("am")
        .args([
            "start",
            "--user",
            "0",
            "-a",
            "android.intent.action.VIEW",
            "-d",
            player_url,
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| {
            CoreError::Player(format!(
                "Không thể mở trình phát trình duyệt trên Android: {e}"
            ))
        })?;

    if status.success() {
        Ok(())
    } else {
        Err(CoreError::Player(
            "Không mở được URL trình phát trên trình duyệt Android".to_string(),
        ))
    }
}

fn launch_media_on_desktop(proxy_url: &str, title: &str, position_sec: u64) -> CoreResult<()> {
    let mut mpv_cmd = Command::new("mpv");
    mpv_cmd
        .arg(proxy_url)
        .arg(format!("--force-media-title={title}"))
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    if position_sec > 5 {
        mpv_cmd.arg(format!("--start={position_sec}"));
    }

    if mpv_cmd.spawn().is_ok() {
        return Ok(());
    }

    let mut vlc_cmd = Command::new("vlc");
    vlc_cmd
        .arg(proxy_url)
        .arg(format!("--meta-title={title}"))
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if position_sec > 5 {
        vlc_cmd.arg(format!("--start-time={position_sec}"));
    }

    vlc_cmd.spawn().map(|_| ()).map_err(|e| {
        CoreError::Player(format!(
            "Không tìm thấy `mpv` hoặc `vlc` trên máy tính để phát video: {e}"
        ))
    })
}

fn launch_web_player_on_desktop(player_url: &str) -> CoreResult<()> {
    let app_arg = format!("--app={player_url}");

    // Ưu tiên mở cửa sổ App-mode không viền trình duyệt (giống hệt cửa sổ mpv độc lập!)
    let chromium_candidates: &[&str] = if cfg!(target_os = "windows") {
        &["msedge", "chrome", "brave"]
    } else if cfg!(target_os = "macos") {
        &[]
    } else {
        &[
            "google-chrome",
            "google-chrome-stable",
            "chromium",
            "chromium-browser",
            "brave-browser",
            "microsoft-edge",
        ]
    };

    for bin in chromium_candidates {
        if Command::new(bin)
            .arg(&app_arg)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .is_ok()
        {
            return Ok(());
        }
    }

    // Fallback về trình mở URL mặc định của từng hệ điều hành
    if cfg!(target_os = "windows") {
        Command::new("cmd")
            .args(["/C", "start", "", player_url])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(|e| CoreError::Player(format!("Không thể mở trình phát trên Windows: {e}")))
    } else if cfg!(target_os = "macos") {
        Command::new("open")
            .arg(player_url)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(|e| CoreError::Player(format!("Không thể mở trình phát trên macOS: {e}")))
    } else {
        Command::new("xdg-open")
            .arg(player_url)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(|_| ())
            .map_err(|e| CoreError::Player(format!("Không thể mở trình phát qua xdg-open: {e}")))
    }
}

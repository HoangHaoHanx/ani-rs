use crate::error::{CoreError, CoreResult};
use std::process::{Command, Stdio};

pub fn is_termux_env() -> bool {
    std::env::var("TERMUX_VERSION").is_ok()
        || std::env::var("PREFIX")
            .map(|p| p.contains("com.termux") || p.contains("ai.antigem"))
            .unwrap_or(false)
}

/// Khởi chạy trình phát ngoài theo môi trường:
/// - Termux / Android: bắn Android Intent qua `am start` tới `mpv-android` / VLC / trình phát mặc định.
/// - Desktop (Linux / macOS / Windows): gọi `mpv` (truyền `--start=<position_sec>`), fallback sang `vlc`.
pub fn launch_external_player(
    proxy_url: &str,
    title: &str,
    position_sec: u64,
    preferred_android_pkg: &str,
) -> CoreResult<()> {
    if is_termux_env() {
        return launch_on_termux(proxy_url, title, preferred_android_pkg);
    }
    launch_on_desktop(proxy_url, title, position_sec)
}

fn launch_on_termux(proxy_url: &str, title: &str, preferred_pkg: &str) -> CoreResult<()> {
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

    // Fallback mở bộ chọn ứng dụng video trên Android (ACTION_VIEW + application/x-mpegURL)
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

fn launch_on_desktop(proxy_url: &str, title: &str, position_sec: u64) -> CoreResult<()> {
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

    // Fallback sang VLC nếu máy chưa cài mpv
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
            "Không tìm thấy `mpv` hoặc `vlc` trên hệ thống để phát video: {e}"
        ))
    })
}

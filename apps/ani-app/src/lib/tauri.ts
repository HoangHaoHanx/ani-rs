import { invoke } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";

export interface AnimeItem {
  id: string;
  title: string;
  alt_title: string | null;
  poster_url: string;
  latest_ep: string | null;
  rating: number | null;
  year: number | null;
}

export interface Episode {
  id: string;
  name: string;
  slug: string;
  number: number;
}

export interface AnimeDetail {
  id: string;
  title: string;
  alt_title: string | null;
  poster_url: string;
  banner_url: string | null;
  synopsis: string;
  genres: string[];
  status: string | null;
  year: number | null;
  rating: number | null;
  episodes: Episode[];
}

export type StreamFormat = "hls" | "mp4" | "iframe";

export interface ServerOption {
  id: string;
  name: string;
  is_active: boolean;
}

export interface PlayableStream {
  proxy_url: string;
  original_url: string;
  format: StreamFormat;
  servers: ServerOption[];
  active_server: string;
}

export interface WatchProgress {
  anime_id: string;
  provider: string;
  title: string;
  poster_url: string;
  ep_id: string;
  ep_name: string;
  position_sec: number;
  duration_sec: number;
  updated_at: number;
}

export interface HomeData {
  banner: AnimeItem[];
  recent: AnimeItem[];
  trending: AnimeItem[];
  continue_watching: WatchProgress[];
  active_domain: string;
  domain_warning: string | null;
}

export type PlayerMode = "in_app" | "external";

export interface AppSettings {
  custom_domain: string;
  remote_domains_url: string;
  enable_doh: boolean;
  doh_provider: string;
  player_mode: PlayerMode;
  external_player_pkg: string;
  custom_cookie: string;
  custom_user_agent: string;
}

export interface DomainStatus {
  url: string;
  normalized_origin: string;
  reachable: boolean;
  fingerprint_valid: boolean;
  anti_bot_detected: boolean;
  redirected_to: string | null;
  latency_ms: number;
  status_code: number | null;
  message: string;
}

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

function getWebBridgeBaseUrl(): string {
  if (typeof window !== "undefined") {
    const params = new URLSearchParams(window.location.search);
    const customBridge = params.get("bridge");
    if (customBridge) return customBridge.replace(/\/+$/, "");
  }
  return (import.meta.env.VITE_ANI_BRIDGE_URL as string | undefined) || "http://127.0.0.1:8787";
}

async function callCore<T>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
  if (isTauriRuntime()) {
    return invoke<T>(cmd, args);
  }

  const res = await fetch(`${getWebBridgeBaseUrl()}/api/invoke/${cmd}`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(args),
  });

  if (!res.ok) {
    let errText = `HTTP ${res.status}`;
    try {
      const errJson = (await res.json()) as { error?: string };
      if (errJson.error) errText = errJson.error;
    } catch {
      // ignore JSON parse failure
    }
    throw new Error(errText);
  }
  return (await res.json()) as T;
}

export const api = {
  getHome: () => callCore<HomeData>("get_home"),

  searchAnime: (query: string, page = 1) =>
    callCore<AnimeItem[]>("search_anime", { query, page }),

  getAnimeDetail: (animeId: string) =>
    callCore<AnimeDetail>("get_anime_detail", { animeId, anime_id: animeId }),

  getStreamUrl: (epId: string, serverId?: string | null) =>
    callCore<PlayableStream>("get_stream_url", {
      epId,
      ep_id: epId,
      serverId: serverId ?? null,
      server_id: serverId ?? null,
    }),

  saveWatchProgress: (progress: WatchProgress) =>
    callCore<void>("save_watch_progress", { progress }),

  getWatchHistory: (limit = 30) =>
    callCore<WatchProgress[]>("get_watch_history", { limit }),

  toggleBookmark: (item: AnimeItem) =>
    callCore<boolean>("toggle_bookmark", { item }),

  getBookmarks: () => callCore<AnimeItem[]>("get_bookmarks"),

  getSettings: () => callCore<AppSettings>("get_settings"),

  updateSettings: (settings: AppSettings) =>
    callCore<void>("update_settings", { settings }),

  testDomainConnection: (url: string) =>
    callCore<DomainStatus>("test_domain_connection", { url }),

  ensureProxyAlive: () => callCore<number>("ensure_proxy_alive"),

  openExternalPlayer: async (
    proxyUrl: string,
    title: string,
    positionSec: number,
    preferredPkg = "is.xyz.mpv"
  ) => {
    const lower = proxyUrl.toLowerCase();
    const isDirectMedia =
      lower.startsWith("http://127.0.0.1:") ||
      lower.startsWith("http://localhost:") ||
      lower.includes(".m3u8") ||
      lower.includes(".mp4");

    const isAndroid = /Android/i.test(navigator.userAgent);
    if (isAndroid && isTauriRuntime()) {
      if (isDirectMedia) {
        const scheme = lower.startsWith("https://") ? "https" : "http";
        const stripped = proxyUrl.replace(/^https?:\/\//, "");
        const pkgPart =
          preferredPkg && preferredPkg !== "auto" ? `package=${preferredPkg};` : "";
        const safeTitle = encodeURIComponent(title);
        window.location.href = `intent://${stripped}#Intent;scheme=${scheme};type=application/x-mpegURL;${pkgPart}S.title=${safeTitle};end`;
        return;
      }
      await openUrl(proxyUrl);
      return;
    }

    return callCore<void>("open_external_player", {
      proxyUrl,
      proxy_url: proxyUrl,
      title,
      positionSec,
      position_sec: positionSec,
    });
  },
};

/**
 * Kiểm tra endpoint `/health` của Local HLS Proxy; nếu OS đóng socket khi app ngủ nền,
 * tự gọi Rust khởi động lại Proxy và thay port mới vào URL stream hiện tại.
 */
export async function verifyOrRestartProxy(currentStreamUrl?: string): Promise<{
  port: number;
  updatedStreamUrl?: string;
}> {
  if (currentStreamUrl) {
    const match = currentStreamUrl.match(/^http:\/\/127\.0\.0\.1:(\d+)\//);
    if (match) {
      const existingPort = Number(match[1]);
      try {
        const health = await fetch(`http://127.0.0.1:${existingPort}/health`, {
          cache: "no-store",
        });
        if (health.ok) {
          return { port: existingPort, updatedStreamUrl: currentStreamUrl };
        }
      } catch {
        // Proxy port cũ đã chết, gọi Rust tạo lại bên dưới
      }
    }
  }

  const newPort = await api.ensureProxyAlive();
  const updatedStreamUrl = currentStreamUrl
    ? currentStreamUrl.replace(/^http:\/\/127\.0\.0\.1:\d+\//, `http://127.0.0.1:${newPort}/`)
    : undefined;

  return { port: newPort, updatedStreamUrl };
}

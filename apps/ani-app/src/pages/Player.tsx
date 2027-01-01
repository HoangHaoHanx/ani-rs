import React, { useCallback, useEffect, useRef, useState } from "react";
import {
  ArrowLeft,
  ExternalLink,
  Maximize,
  PictureInPicture2,
  Server,
  SkipBack,
  SkipForward,
  Loader2,
  AlertCircle,
} from "lucide-react";
import {
  api,
  type AnimeDetail,
  type AppSettings,
  type Episode,
  type PlayableStream,
} from "../lib/tauri";
import { VideoPlayer, type VideoPlayerHandle } from "../components/VideoPlayer";
import { EpisodeGrid } from "../components/EpisodeGrid";

interface PlayerPageProps {
  detail: AnimeDetail;
  episode: Episode;
  initialPositionSec: number;
  onBackToDetail: () => void;
  onChangeEpisode: (ep: Episode) => void;
}

export const Player: React.FC<PlayerPageProps> = ({
  detail,
  episode,
  initialPositionSec,
  onBackToDetail,
  onChangeEpisode,
}) => {
  const playerHandleRef = useRef<VideoPlayerHandle | null>(null);
  const [stream, setStream] = useState<PlayableStream | null>(null);
  const [selectedServer, setSelectedServer] = useState<string | null>(null);
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [extPlayerNotice, setExtPlayerNotice] = useState<string | null>(null);

  useEffect(() => {
    setSelectedServer(null);
  }, [episode.id]);

  useEffect(() => {
    api.getSettings().then(setSettings).catch(() => {});
  }, []);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError(null);
    setExtPlayerNotice(null);

    api
      .getStreamUrl(episode.id, selectedServer)
      .then(async (res) => {
        if (cancelled) return;
        setStream(res);

        const cfg = settings ?? (await api.getSettings().catch(() => null));
        if (cfg?.player_mode === "external" && res.format !== "iframe") {
          try {
            await api.openExternalPlayer(
              res.proxy_url,
              `${detail.title} - Tập ${episode.name}`,
              initialPositionSec,
              cfg.external_player_pkg
            );
            setExtPlayerNotice(
              `Đã chuyển luồng Local Proxy sang trình phát ngoài (${cfg.external_player_pkg || "mpv/VLC"}).`
            );
          } catch (e) {
            setExtPlayerNotice(
              `Không mở tự động được trình phát ngoài: ${
                e instanceof Error ? e.message : String(e)
              }. Đang phát bằng trình phát trong App.`
            );
          }
        }
      })
      .catch((err) => {
        if (!cancelled) {
          setError(err instanceof Error ? err.message : String(err));
        }
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });

    return () => {
      cancelled = true;
    };
  }, [episode.id, selectedServer, detail.title, episode.name, initialPositionSec, settings]);

  const handleSaveProgress = useCallback(
    (positionSec: number, durationSec: number) => {
      api
        .saveWatchProgress({
          anime_id: detail.id,
          provider: "avs",
          title: detail.title,
          poster_url: detail.poster_url,
          ep_id: episode.id,
          ep_name: episode.name,
          position_sec: positionSec,
          duration_sec: durationSec,
          updated_at: Math.floor(Date.now() / 1000),
        })
        .catch(() => {});
    },
    [detail.id, detail.title, detail.poster_url, episode.id, episode.name]
  );

  const currentIdx = detail.episodes.findIndex((e) => e.id === episode.id);
  const prevEp = currentIdx > 0 ? detail.episodes[currentIdx - 1] : null;
  const nextEp =
    currentIdx >= 0 && currentIdx < detail.episodes.length - 1
      ? detail.episodes[currentIdx + 1]
      : null;

  const handleOpenExternalNow = async () => {
    if (!stream) return;
    try {
      await api.openExternalPlayer(
        stream.proxy_url,
        `${detail.title} - Tập ${episode.name}`,
        initialPositionSec,
        settings?.external_player_pkg || "is.xyz.mpv"
      );
      setExtPlayerNotice("Đã mở trình phát rời.");
    } catch (err) {
      setExtPlayerNotice(err instanceof Error ? err.message : String(err));
    }
  };

  return (
    <div className="space-y-5 pb-8">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <button
          type="button"
          onClick={onBackToDetail}
          className="inline-flex items-center gap-1.5 rounded-lg bg-zinc-900 border border-zinc-800 px-3 py-1.5 text-xs font-medium text-zinc-200 hover:border-zinc-700"
        >
          <ArrowLeft className="w-4 h-4" /> {detail.title}
        </button>

        <div className="flex items-center gap-2">
          <button
            type="button"
            disabled={!prevEp}
            onClick={() => prevEp && onChangeEpisode(prevEp)}
            className="inline-flex items-center gap-1 rounded-lg bg-zinc-900 border border-zinc-800 disabled:opacity-40 px-2.5 py-1.5 text-xs text-zinc-200"
          >
            <SkipBack className="w-3.5 h-3.5" /> Tập trước
          </button>
          <button
            type="button"
            disabled={!nextEp}
            onClick={() => nextEp && onChangeEpisode(nextEp)}
            className="inline-flex items-center gap-1 rounded-lg bg-zinc-900 border border-zinc-800 disabled:opacity-40 px-2.5 py-1.5 text-xs text-zinc-200"
          >
            Tập tiếp <SkipForward className="w-3.5 h-3.5" />
          </button>
        </div>
      </div>

      {loading && (
        <div className="aspect-video w-full rounded-2xl bg-zinc-900 border border-zinc-800 flex flex-col items-center justify-center gap-2">
          <Loader2 className="w-8 h-8 text-violet-400 animate-spin" />
          <p className="text-xs text-zinc-400">
            Đang tải luồng phát cho Tập {episode.name}...
          </p>
        </div>
      )}

      {!loading && error && (
        <div className="rounded-2xl border border-rose-700/50 bg-rose-950/30 p-6 space-y-2 text-center">
          <AlertCircle className="w-8 h-8 text-rose-400 mx-auto" />
          <p className="text-xs sm:text-sm text-rose-200">{error}</p>
        </div>
      )}

      {!loading && stream && (
        <VideoPlayer
          ref={playerHandleRef}
          streamUrl={stream.proxy_url}
          format={stream.format}
          title={`${detail.title} — Tập ${episode.name}`}
          initialPositionSec={initialPositionSec}
          onSaveProgress={handleSaveProgress}
          onEnded={() => {
            if (nextEp) onChangeEpisode(nextEp);
          }}
        />
      )}

      {extPlayerNotice && (
        <div className="rounded-xl border border-violet-500/40 bg-violet-950/30 px-3.5 py-2.5 text-xs text-violet-200">
          {extPlayerNotice}
        </div>
      )}

      {/* Thanh chọn Server + Nút Full màn hình + Hình trong hình (PiP) + Mở rời */}
      {stream && (
        <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl bg-zinc-900/90 border border-zinc-800 p-3">
          <div className="flex flex-wrap items-center gap-2">
            <span className="inline-flex items-center gap-1 text-xs font-medium text-zinc-400">
              <Server className="w-3.5 h-3.5 text-violet-400" /> Server:
            </span>
            {stream.servers.map((srv) => (
              <button
                key={srv.id}
                type="button"
                onClick={() => setSelectedServer(srv.id)}
                className={`rounded-lg px-3 py-1 text-xs font-semibold transition-colors ${
                  srv.is_active
                    ? "bg-violet-600 text-white"
                    : "bg-zinc-800 text-zinc-300 hover:bg-zinc-700"
                }`}
              >
                {srv.name}
              </button>
            ))}
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              onClick={() => playerHandleRef.current?.toggleFullscreen()}
              className="inline-flex items-center gap-1.5 rounded-lg bg-violet-600 hover:bg-violet-500 px-3 py-1.5 text-xs font-semibold text-white shadow-sm transition-colors"
            >
              <Maximize className="w-3.5 h-3.5" />
              Toàn màn hình
            </button>

            <button
              type="button"
              onClick={() => playerHandleRef.current?.togglePip()}
              className="inline-flex items-center gap-1.5 rounded-lg bg-zinc-800 hover:bg-zinc-700 border border-zinc-700 px-3 py-1.5 text-xs font-medium text-zinc-100 transition-colors"
            >
              <PictureInPicture2 className="w-3.5 h-3.5 text-violet-400" />
              Hình trong hình
            </button>

            <button
              type="button"
              onClick={handleOpenExternalNow}
              className="inline-flex items-center gap-1.5 rounded-lg bg-zinc-800 hover:bg-zinc-700 border border-zinc-700 px-3 py-1.5 text-xs font-medium text-zinc-200 transition-colors"
            >
              <ExternalLink className="w-3.5 h-3.5 text-violet-400" />
              {stream.format === "iframe"
                ? "Mở cửa sổ rời"
                : "Mở bằng mpv / VLC"}
            </button>
          </div>
        </div>
      )}

      <EpisodeGrid
        episodes={detail.episodes}
        activeEpId={episode.id}
        onSelectEpisode={onChangeEpisode}
      />
    </div>
  );
};

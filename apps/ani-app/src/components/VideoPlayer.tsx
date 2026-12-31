import React, { useCallback, useEffect, useRef, useState } from "react";
import Hls from "hls.js";
import {
  Maximize,
  Minimize,
  RotateCcw,
  RotateCw,
  Sun,
  Volume2,
  Loader2,
  AlertTriangle,
} from "lucide-react";
import { verifyOrRestartProxy, type StreamFormat } from "../lib/tauri";

interface VideoPlayerProps {
  streamUrl: string;
  format: StreamFormat;
  title: string;
  initialPositionSec: number;
  onSaveProgress: (positionSec: number, durationSec: number) => void;
  onEnded?: () => void;
}

export const VideoPlayer: React.FC<VideoPlayerProps> = ({
  streamUrl,
  format,
  title,
  initialPositionSec,
  onSaveProgress,
  onEnded,
}) => {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const hlsRef = useRef<Hls | null>(null);
  const appliedSeekRef = useRef(false);
  const iframeElapsedRef = useRef(initialPositionSec);
  const lastTapRef = useRef<{ time: number; side: "left" | "right" | "center" }>({
    time: 0,
    side: "center",
  });
  const touchDragRef = useRef<{
    startY: number;
    side: "left" | "right";
    initialVal: number;
    active: boolean;
  } | null>(null);

  const [effectiveUrl, setEffectiveUrl] = useState(streamUrl);
  const [isBuffering, setIsBuffering] = useState(true);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [isFullscreen, setIsFullscreen] = useState(false);
  const [seekBadge, setSeekBadge] = useState<"-10s" | "+10s" | null>(null);
  const [brightness, setBrightness] = useState(100);
  const [hudOverlay, setHudOverlay] = useState<string | null>(null);

  useEffect(() => {
    setEffectiveUrl(streamUrl);
    appliedSeekRef.current = false;
    iframeElapsedRef.current = initialPositionSec;
    setErrorMsg(null);
    setIsBuffering(true);
  }, [streamUrl, initialPositionSec]);

  const reportCurrentProgress = useCallback(() => {
    if (format === "iframe") {
      onSaveProgress(Math.max(1, Math.floor(iframeElapsedRef.current)), 0);
      return;
    }
    const v = videoRef.current;
    if (!v || Number.isNaN(v.currentTime) || v.currentTime < 2) return;
    const pos = Math.floor(v.currentTime);
    const dur = Number.isFinite(v.duration) ? Math.floor(v.duration) : 0;
    onSaveProgress(pos, dur);
  }, [format, onSaveProgress]);

  // Lưu lịch sử tập đang xem khi phát qua chế độ nhúng Iframe WebView (DU / DU #2 / HDX)
  useEffect(() => {
    if (format !== "iframe") return;
    onSaveProgress(Math.max(1, Math.floor(iframeElapsedRef.current)), 0);
    const timer = window.setInterval(() => {
      if (document.visibilityState === "visible") {
        iframeElapsedRef.current += 10;
        onSaveProgress(Math.floor(iframeElapsedRef.current), 0);
      }
    }, 10_000);
    return () => window.clearInterval(timer);
  }, [format, effectiveUrl, onSaveProgress]);

  // Khởi tạo hls.js / Native Video qua Local HLS Proxy (khi format là hls hoặc mp4)
  useEffect(() => {
    if (format === "iframe") return;
    const video = videoRef.current;
    if (!video || !effectiveUrl) return;

    setIsBuffering(true);
    setErrorMsg(null);

    if (hlsRef.current) {
      hlsRef.current.destroy();
      hlsRef.current = null;
    }

    const applyInitialSeek = () => {
      if (!appliedSeekRef.current && initialPositionSec > 5) {
        video.currentTime = initialPositionSec;
      }
      appliedSeekRef.current = true;
    };

    if (format === "hls" && Hls.isSupported()) {
      const hls = new Hls({
        enableWorker: true,
        maxBufferLength: 30,
        maxMaxBufferLength: 60,
        backBufferLength: 15,
      });
      hlsRef.current = hls;

      hls.loadSource(effectiveUrl);
      hls.attachMedia(video);

      hls.on(Hls.Events.MANIFEST_PARSED, () => {
        applyInitialSeek();
        video.play().catch(() => {});
      });

      hls.on(Hls.Events.ERROR, async (_evt, data) => {
        if (!data.fatal) return;
        if (data.type === Hls.ErrorTypes.NETWORK_ERROR) {
          try {
            const recovered = await verifyOrRestartProxy(effectiveUrl);
            if (recovered.updatedStreamUrl && recovered.updatedStreamUrl !== effectiveUrl) {
              setEffectiveUrl(recovered.updatedStreamUrl);
              return;
            }
          } catch {
            // ignore
          }
          hls.startLoad();
        } else if (data.type === Hls.ErrorTypes.MEDIA_ERROR) {
          hls.recoverMediaError();
        } else {
          setErrorMsg(`Lỗi giải mã luồng HLS (${data.details}). Hãy thử đổi Server bên dưới.`);
          hls.destroy();
        }
      });
    } else {
      video.src = effectiveUrl;
      video.addEventListener("loadedmetadata", applyInitialSeek, { once: true });
      video.play().catch(() => {});
    }

    return () => {
      reportCurrentProgress();
      if (hlsRef.current) {
        hlsRef.current.destroy();
        hlsRef.current = null;
      }
    };
  }, [effectiveUrl, format, initialPositionSec, reportCurrentProgress]);

  // Lưu tiến độ định kỳ mỗi 10 giây cho trình phát HLS/MP4
  useEffect(() => {
    if (format === "iframe") return;
    const timer = window.setInterval(() => {
      const v = videoRef.current;
      if (v && !v.paused) {
        reportCurrentProgress();
      }
    }, 10_000);
    return () => window.clearInterval(timer);
  }, [format, reportCurrentProgress]);

  // Android Lifecycle: khi quay lại app từ nền, kiểm tra /health của Local HLS Proxy
  useEffect(() => {
    if (format === "iframe") return;
    const handleVisibility = async () => {
      if (document.visibilityState === "hidden") {
        reportCurrentProgress();
      } else if (document.visibilityState === "visible") {
        try {
          const recovered = await verifyOrRestartProxy(effectiveUrl);
          if (recovered.updatedStreamUrl && recovered.updatedStreamUrl !== effectiveUrl) {
            const savedPos = videoRef.current?.currentTime ?? initialPositionSec;
            appliedSeekRef.current = false;
            setEffectiveUrl(recovered.updatedStreamUrl);
            setTimeout(() => {
              if (videoRef.current && savedPos > 2) {
                videoRef.current.currentTime = savedPos;
              }
            }, 400);
          }
        } catch {
          // ignore
        }
      }
    };

    document.addEventListener("visibilitychange", handleVisibility);
    return () => document.removeEventListener("visibilitychange", handleVisibility);
  }, [format, effectiveUrl, initialPositionSec, reportCurrentProgress]);

  // Phím tắt bàn phím cho bản Máy tính (Desktop Windows / Linux / macOS)
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const tag = (e.target as HTMLElement | null)?.tagName?.toLowerCase();
      if (tag === "input" || tag === "textarea" || tag === "select") return;

      if (e.key === "f" || e.key === "F") {
        e.preventDefault();
        const el = containerRef.current;
        if (el) {
          if (!document.fullscreenElement) {
            el.requestFullscreen().catch(() => {});
          } else {
            document.exitFullscreen().catch(() => {});
          }
        }
        return;
      }

      if (format === "iframe") return;
      const v = videoRef.current;
      if (!v) return;

      if (e.key === " " || e.key === "k") {
        e.preventDefault();
        if (v.paused) v.play().catch(() => {});
        else v.pause();
      } else if (e.key === "ArrowLeft" || e.key === "j") {
        e.preventDefault();
        v.currentTime = Math.max(0, v.currentTime - 10);
        setSeekBadge("-10s");
        window.setTimeout(() => setSeekBadge(null), 650);
      } else if (e.key === "ArrowRight" || e.key === "l") {
        e.preventDefault();
        v.currentTime = Math.min(v.duration || Infinity, v.currentTime + 10);
        setSeekBadge("+10s");
        window.setTimeout(() => setSeekBadge(null), 650);
      } else if (e.key === "m" || e.key === "M") {
        e.preventDefault();
        v.muted = !v.muted;
      }
    };

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [format]);

  // Theo dõi trạng thái Fullscreen & tự động khóa xoay ngang trên Mobile
  useEffect(() => {
    const onFsChange = () => {
      const active = Boolean(document.fullscreenElement);
      setIsFullscreen(active);
      const orientation = screen.orientation as ScreenOrientation & {
        lock?: (mode: string) => Promise<void>;
        unlock?: () => void;
      };
      if (active) {
        orientation?.lock?.("landscape").catch(() => {});
      } else {
        orientation?.unlock?.();
      }
    };
    document.addEventListener("fullscreenchange", onFsChange);
    return () => document.removeEventListener("fullscreenchange", onFsChange);
  }, []);

  const toggleFullscreen = async () => {
    const el = containerRef.current;
    if (!el) return;
    try {
      if (!document.fullscreenElement) {
        await el.requestFullscreen();
      } else {
        await document.exitFullscreen();
      }
    } catch {
      const v = videoRef.current as HTMLVideoElement & { webkitEnterFullscreen?: () => void };
      v?.webkitEnterFullscreen?.();
    }
  };

  if (format === "iframe") {
    return (
      <div
        ref={containerRef}
        className="relative w-full aspect-video bg-black rounded-2xl overflow-hidden border border-zinc-800 shadow-2xl"
      >
        <iframe
          key={effectiveUrl}
          src={effectiveUrl}
          title={title}
          allow="autoplay; fullscreen; encrypted-media; picture-in-picture"
          allowFullScreen
          referrerPolicy="no-referrer-when-downgrade"
          onLoad={() => setIsBuffering(false)}
          className="h-full w-full border-0 bg-black"
        />

        {/* Nút xoay ngang Toàn màn hình nổi góc phải trên (chống vướng nút điều khiển của JWPlayer bên dưới) */}
        <button
          type="button"
          onClick={toggleFullscreen}
          title="Toàn màn hình (Xoay ngang)"
          className="absolute top-2.5 right-2.5 z-10 rounded-lg bg-black/65 hover:bg-violet-600/90 p-2 text-white backdrop-blur-sm border border-white/10 transition-colors"
        >
          {isFullscreen ? (
            <Minimize className="w-4 h-4" />
          ) : (
            <Maximize className="w-4 h-4" />
          )}
        </button>

        {isBuffering && (
          <div className="pointer-events-none absolute inset-0 flex items-center justify-center bg-black/45">
            <Loader2 className="w-9 h-9 text-violet-400 animate-spin" />
          </div>
        )}
      </div>
    );
  }

  const seekBy = (deltaSec: number) => {
    const v = videoRef.current;
    if (!v) return;
    const next = Math.max(0, Math.min(v.duration || Infinity, v.currentTime + deltaSec));
    v.currentTime = next;
    setSeekBadge(deltaSec < 0 ? "-10s" : "+10s");
    window.setTimeout(() => setSeekBadge(null), 650);
  };

  const handleTouchStart = (e: React.TouchEvent<HTMLDivElement>) => {
    if (e.touches.length !== 1) return;
    const touch = e.touches[0];
    const rect = e.currentTarget.getBoundingClientRect();
    const relX = (touch.clientX - rect.left) / rect.width;
    const side: "left" | "right" | "center" =
      relX < 0.35 ? "left" : relX > 0.65 ? "right" : "center";

    const now = Date.now();
    if (
      side !== "center" &&
      now - lastTapRef.current.time < 300 &&
      lastTapRef.current.side === side
    ) {
      e.preventDefault();
      seekBy(side === "left" ? -10 : 10);
      lastTapRef.current = { time: 0, side: "center" };
      return;
    }
    lastTapRef.current = { time: now, side };

    if (side !== "center") {
      touchDragRef.current = {
        startY: touch.clientY,
        side,
        initialVal: side === "left" ? brightness : (videoRef.current?.volume ?? 1) * 100,
        active: false,
      };
    }
  };

  const handleTouchMove = (e: React.TouchEvent<HTMLDivElement>) => {
    const drag = touchDragRef.current;
    if (!drag || e.touches.length !== 1) return;
    const dy = drag.startY - e.touches[0].clientY;
    if (!drag.active && Math.abs(dy) < 24) return;
    drag.active = true;

    const deltaPct = (dy / 180) * 100;
    if (drag.side === "left") {
      const nextB = Math.round(Math.max(45, Math.min(130, drag.initialVal + deltaPct)));
      setBrightness(nextB);
      setHudOverlay(`Độ sáng: ${nextB}%`);
    } else if (videoRef.current) {
      const nextV = Math.round(Math.max(0, Math.min(100, drag.initialVal + deltaPct)));
      videoRef.current.volume = nextV / 100;
      videoRef.current.muted = nextV === 0;
      setHudOverlay(`Âm lượng: ${nextV}%`);
    }
  };

  const handleTouchEnd = () => {
    if (touchDragRef.current?.active) {
      window.setTimeout(() => setHudOverlay(null), 700);
    }
    touchDragRef.current = null;
  };

  return (
    <div
      ref={containerRef}
      onTouchStart={handleTouchStart}
      onTouchMove={handleTouchMove}
      onTouchEnd={handleTouchEnd}
      className="relative w-full aspect-video bg-black rounded-2xl overflow-hidden border border-zinc-800 shadow-2xl select-none"
    >
      <video
        ref={videoRef}
        controls
        playsInline
        style={{ filter: `brightness(${brightness}%)` }}
        onWaiting={() => setIsBuffering(true)}
        onPlaying={() => setIsBuffering(false)}
        onCanPlay={() => setIsBuffering(false)}
        onPause={reportCurrentProgress}
        onEnded={() => {
          reportCurrentProgress();
          onEnded?.();
        }}
        className="h-full w-full object-contain bg-black"
      />

      <div className="pointer-events-none absolute top-0 inset-x-0 flex items-center justify-between bg-gradient-to-b from-black/75 to-transparent px-3.5 py-2.5">
        <p className="text-xs sm:text-sm font-medium text-zinc-100 truncate pr-4">
          {title}
        </p>
        <div className="pointer-events-auto flex items-center gap-1.5">
          <button
            type="button"
            onClick={() => seekBy(-10)}
            title="Lùi 10 giây"
            className="rounded-lg bg-black/55 hover:bg-black/80 p-1.5 text-zinc-200 backdrop-blur-sm"
          >
            <RotateCcw className="w-4 h-4" />
          </button>
          <button
            type="button"
            onClick={() => seekBy(10)}
            title="Tua 10 giây"
            className="rounded-lg bg-black/55 hover:bg-black/80 p-1.5 text-zinc-200 backdrop-blur-sm"
          >
            <RotateCw className="w-4 h-4" />
          </button>
          <button
            type="button"
            onClick={toggleFullscreen}
            title="Toàn màn hình (Xoay ngang)"
            className="rounded-lg bg-violet-600/85 hover:bg-violet-500 p-1.5 text-white backdrop-blur-sm"
          >
            {isFullscreen ? (
              <Minimize className="w-4 h-4" />
            ) : (
              <Maximize className="w-4 h-4" />
            )}
          </button>
        </div>
      </div>

      {seekBadge && (
        <div
          className={`pointer-events-none absolute top-1/2 -translate-y-1/2 ${
            seekBadge === "-10s" ? "left-8" : "right-8"
          } rounded-full bg-black/75 backdrop-blur-md px-4 py-2 text-sm font-bold text-violet-300 border border-violet-500/40 animate-pulse`}
        >
          {seekBadge}
        </div>
      )}

      {hudOverlay && (
        <div className="pointer-events-none absolute top-14 left-1/2 -translate-x-1/2 flex items-center gap-2 rounded-full bg-black/80 px-3.5 py-1.5 text-xs font-semibold text-white border border-zinc-700">
          {hudOverlay.startsWith("Độ sáng") ? (
            <Sun className="w-3.5 h-3.5 text-amber-400" />
          ) : (
            <Volume2 className="w-3.5 h-3.5 text-violet-400" />
          )}
          {hudOverlay}
        </div>
      )}

      {isBuffering && !errorMsg && (
        <div className="pointer-events-none absolute inset-0 flex items-center justify-center bg-black/30">
          <Loader2 className="w-9 h-9 text-violet-400 animate-spin" />
        </div>
      )}

      {errorMsg && (
        <div className="absolute inset-0 flex flex-col items-center justify-center bg-black/85 p-5 text-center">
          <AlertTriangle className="w-9 h-9 text-amber-400 mb-2" />
          <p className="text-xs sm:text-sm text-zinc-200 max-w-md">{errorMsg}</p>
        </div>
      )}
    </div>
  );
};

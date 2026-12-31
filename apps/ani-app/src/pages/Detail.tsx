import React, { useEffect, useState } from "react";
import {
  ArrowLeft,
  Bookmark,
  BookmarkCheck,
  Play,
  Star,
  Calendar,
  Info,
  Loader2,
} from "lucide-react";
import {
  api,
  type AnimeDetail,
  type Episode,
  type WatchProgress,
} from "../lib/tauri";
import { EpisodeGrid } from "../components/EpisodeGrid";

interface DetailProps {
  animeId: string;
  onBack: () => void;
  onPlayEpisode: (detail: AnimeDetail, ep: Episode, resumeSec: number) => void;
}

export const Detail: React.FC<DetailProps> = ({
  animeId,
  onBack,
  onPlayEpisode,
}) => {
  const [detail, setDetail] = useState<AnimeDetail | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [bookmarked, setBookmarked] = useState(false);
  const [savedProgress, setSavedProgress] = useState<WatchProgress | null>(null);

  useEffect(() => {
    let cancelled = false;
    setLoading(true);
    setError(null);

    Promise.all([
      api.getAnimeDetail(animeId),
      api.getBookmarks().catch(() => []),
      api.getWatchHistory(50).catch(() => []),
    ])
      .then(([d, bookmarks, history]) => {
        if (cancelled) return;
        setDetail(d);
        setBookmarked(bookmarks.some((b) => b.id === d.id));
        const match = history.find((h) => h.anime_id === d.id) ?? null;
        setSavedProgress(match);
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
  }, [animeId]);

  const handleToggleBookmark = async () => {
    if (!detail) return;
    try {
      const next = await api.toggleBookmark({
        id: detail.id,
        title: detail.title,
        alt_title: detail.alt_title,
        poster_url: detail.poster_url,
        latest_ep: detail.episodes[detail.episodes.length - 1]?.name ?? null,
        rating: detail.rating,
        year: detail.year,
      });
      setBookmarked(next);
    } catch {
      // ignore
    }
  };

  const handlePrimaryPlay = () => {
    if (!detail || detail.episodes.length === 0) return;
    if (savedProgress) {
      const found = detail.episodes.find((e) => e.id === savedProgress.ep_id);
      if (found) {
        onPlayEpisode(detail, found, savedProgress.position_sec);
        return;
      }
    }
    onPlayEpisode(detail, detail.episodes[0], 0);
  };

  if (loading) {
    return (
      <div className="flex flex-col items-center justify-center py-20 gap-3 text-zinc-400">
        <Loader2 className="w-8 h-8 text-violet-400 animate-spin" />
        <p className="text-xs">Đang tải thông tin & danh sách tập...</p>
      </div>
    );
  }

  if (error || !detail) {
    return (
      <div className="space-y-4">
        <button
          type="button"
          onClick={onBack}
          className="inline-flex items-center gap-1.5 text-xs text-zinc-300 hover:text-white"
        >
          <ArrowLeft className="w-4 h-4" /> Quay lại
        </button>
        <div className="rounded-xl border border-rose-700/50 bg-rose-950/40 p-5 text-xs text-rose-200">
          {error || "Không tìm thấy thông tin anime."}
        </div>
      </div>
    );
  }

  return (
    <div className="space-y-6 pb-8">
      <button
        type="button"
        onClick={onBack}
        className="inline-flex items-center gap-1.5 rounded-lg bg-zinc-900 border border-zinc-800 px-3 py-1.5 text-xs font-medium text-zinc-200 hover:border-zinc-700"
      >
        <ArrowLeft className="w-4 h-4" /> Quay lại
      </button>

      {/* Khối Header chi tiết phim */}
      <div className="relative rounded-2xl overflow-hidden border border-zinc-800 bg-zinc-900/90">
        {(detail.banner_url || detail.poster_url) && (
          <img
            src={detail.banner_url || detail.poster_url}
            alt=""
            referrerPolicy="no-referrer"
            className="absolute inset-0 h-full w-full object-cover opacity-20 blur-md scale-105"
          />
        )}
        <div className="relative p-4 sm:p-6 flex flex-col sm:flex-row gap-5">
          <img
            src={detail.poster_url}
            alt={detail.title}
            referrerPolicy="no-referrer"
            className="w-36 sm:w-44 aspect-[2/3] object-cover rounded-xl shadow-2xl border border-white/10 mx-auto sm:mx-0 shrink-0"
          />

          <div className="flex-1 space-y-3">
            <div>
              <h1 className="text-xl sm:text-2xl font-bold text-white">
                {detail.title}
              </h1>
              {detail.alt_title && (
                <p className="text-xs sm:text-sm text-zinc-400 mt-0.5">
                  {detail.alt_title}
                </p>
              )}
            </div>

            <div className="flex flex-wrap items-center gap-2 text-xs">
              {detail.rating !== null && (
                <span className="inline-flex items-center gap-1 rounded-lg bg-amber-500/15 border border-amber-500/30 px-2.5 py-1 text-amber-300 font-semibold">
                  <Star className="w-3.5 h-3.5 fill-amber-400" />
                  {detail.rating.toFixed(1)}
                </span>
              )}
              {detail.year && (
                <span className="inline-flex items-center gap-1 rounded-lg bg-zinc-800 px-2.5 py-1 text-zinc-300">
                  <Calendar className="w-3.5 h-3.5 text-zinc-400" />
                  {detail.year}
                </span>
              )}
              {detail.status && (
                <span className="inline-flex items-center gap-1 rounded-lg bg-emerald-500/15 border border-emerald-500/30 px-2.5 py-1 text-emerald-300">
                  <Info className="w-3.5 h-3.5" />
                  {detail.status}
                </span>
              )}
            </div>

            {detail.genres.length > 0 && (
              <div className="flex flex-wrap gap-1.5">
                {detail.genres.map((g) => (
                  <span
                    key={g}
                    className="rounded-full bg-violet-950/60 border border-violet-700/40 px-2.5 py-0.5 text-[11px] text-violet-200"
                  >
                    {g}
                  </span>
                ))}
              </div>
            )}

            <p className="text-xs sm:text-sm text-zinc-300 leading-relaxed line-clamp-5">
              {detail.synopsis || "Chưa có mô tả nội dung cho bộ anime này."}
            </p>

            <div className="flex flex-wrap items-center gap-2.5 pt-1">
              {detail.episodes.length > 0 && (
                <button
                  type="button"
                  onClick={handlePrimaryPlay}
                  className="inline-flex items-center gap-2 rounded-xl bg-violet-600 hover:bg-violet-500 px-5 py-2.5 text-xs sm:text-sm font-semibold text-white shadow-lg transition-colors"
                >
                  <Play className="w-4 h-4 fill-white" />
                  {savedProgress
                    ? `Xem tiếp Tập ${savedProgress.ep_name}`
                    : `Xem ngay Tập ${detail.episodes[0].name}`}
                </button>
              )}

              <button
                type="button"
                onClick={handleToggleBookmark}
                className={`inline-flex items-center gap-1.5 rounded-xl border px-4 py-2.5 text-xs sm:text-sm font-medium transition-colors ${
                  bookmarked
                    ? "bg-amber-500/20 border-amber-500/50 text-amber-300"
                    : "bg-zinc-800/90 border-zinc-700 text-zinc-200 hover:bg-zinc-800"
                }`}
              >
                {bookmarked ? (
                  <>
                    <BookmarkCheck className="w-4 h-4" /> Đã lưu Tủ phim
                  </>
                ) : (
                  <>
                    <Bookmark className="w-4 h-4" /> Lưu Tủ phim
                  </>
                )}
              </button>
            </div>
          </div>
        </div>
      </div>

      {/* Lưới chọn tập */}
      <EpisodeGrid
        episodes={detail.episodes}
        lastWatchedEpId={savedProgress?.ep_id}
        onSelectEpisode={(ep) => {
          const resume =
            savedProgress && savedProgress.ep_id === ep.id
              ? savedProgress.position_sec
              : 0;
          onPlayEpisode(detail, ep, resume);
        }}
      />
    </div>
  );
};

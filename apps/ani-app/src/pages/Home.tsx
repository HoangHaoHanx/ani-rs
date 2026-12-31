import React, { useEffect, useState } from "react";
import {
  Play,
  Globe,
  RefreshCw,
  ClipboardPaste,
  CheckCircle2,
  AlertCircle,
  Clock,
  Flame,
  Sparkles,
} from "lucide-react";
import { api, type AnimeItem, type HomeData, type WatchProgress } from "../lib/tauri";
import { AnimeCard } from "../components/AnimeCard";

interface HomeProps {
  onSelectAnime: (animeId: string) => void;
  onResumeWatch: (item: WatchProgress) => void;
  onOpenSettings: () => void;
}

export const Home: React.FC<HomeProps> = ({
  onSelectAnime,
  onResumeWatch,
  onOpenSettings,
}) => {
  const [data, setData] = useState<HomeData | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  // Hộp dán nhanh link AnimeVietSub mới ngay tại Trang chủ
  const [showQuickDomainBox, setShowQuickDomainBox] = useState(false);
  const [pastedLink, setPastedLink] = useState("");
  const [updatingDomain, setUpdatingDomain] = useState(false);
  const [domainFeedback, setDomainFeedback] = useState<{
    ok: boolean;
    text: string;
  } | null>(null);

  const loadHome = async () => {
    setLoading(true);
    setError(null);
    try {
      const res = await api.getHome();
      setData(res);
      if (res.domain_warning) {
        setShowQuickDomainBox(true);
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
      setShowQuickDomainBox(true);
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    loadHome();
  }, []);

  const handlePasteFromClipboard = async () => {
    try {
      const text = await navigator.clipboard.readText();
      if (text) setPastedLink(text.trim());
    } catch {
      // Clipboard API có thể yêu cầu dán thủ công trên một số WebView
    }
  };

  const handleApplyNewLink = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!pastedLink.trim()) return;
    setUpdatingDomain(true);
    setDomainFeedback(null);
    try {
      const currentSettings = await api.getSettings();
      await api.updateSettings({
        ...currentSettings,
        custom_domain: pastedLink.trim(),
      });
      const status = await api.testDomainConnection(pastedLink.trim());
      setDomainFeedback({
        ok: status.fingerprint_valid,
        text: `${status.normalized_origin}: ${status.message}`,
      });
      await loadHome();
    } catch (err) {
      setDomainFeedback({
        ok: false,
        text: err instanceof Error ? err.message : String(err),
      });
    } finally {
      setUpdatingDomain(false);
    }
  };

  const featured = data?.banner?.[0];

  return (
    <div className="space-y-6 pb-8">
      {/* Thanh trạng thái nguồn + nút Dán Link Mới nhanh */}
      <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl bg-zinc-900/90 border border-zinc-800 px-3.5 py-2.5">
        <div className="flex items-center gap-2 text-xs text-zinc-300">
          <Globe className="w-4 h-4 text-violet-400 shrink-0" />
          <span>Nguồn hiện tại:</span>
          <code className="rounded bg-zinc-800 px-2 py-0.5 text-violet-300 font-mono">
            {data?.active_domain || "Đang tự dò..."}
          </code>
        </div>
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={() => setShowQuickDomainBox((v) => !v)}
            className="rounded-lg bg-violet-600/20 hover:bg-violet-600/30 border border-violet-500/40 px-2.5 py-1 text-xs font-medium text-violet-300 transition-colors"
          >
            {showQuickDomainBox ? "Ẩn ô dán link" : "Đổi / Dán link mới"}
          </button>
          <button
            type="button"
            onClick={loadHome}
            title="Làm mới"
            className="rounded-lg bg-zinc-800 hover:bg-zinc-700 p-1.5 text-zinc-300"
          >
            <RefreshCw className={`w-3.5 h-3.5 ${loading ? "animate-spin" : ""}`} />
          </button>
        </div>
      </div>

      {/* Hộp cập nhật link nhanh khi web đổi tên miền */}
      {(showQuickDomainBox || data?.domain_warning || error) && (
        <div className="rounded-2xl border border-amber-500/40 bg-gradient-to-br from-amber-950/30 via-zinc-900 to-zinc-900 p-4 space-y-3">
          {(data?.domain_warning || error) && (
            <div className="flex items-start gap-2.5 text-xs text-amber-200">
              <AlertCircle className="w-4 h-4 text-amber-400 shrink-0 mt-0.5" />
              <div className="space-y-1">
                <p className="font-semibold text-amber-300">
                  Cần cập nhật link AnimeVietSub mới hoặc xác thực kết nối
                </p>
                <p className="text-zinc-300 leading-relaxed">
                  {data?.domain_warning || error}
                </p>
              </div>
            </div>
          )}

          <form onSubmit={handleApplyNewLink} className="space-y-2">
            <label className="block text-xs font-medium text-zinc-300">
              Khi web đổi tên miền, bạn chỉ cần lên trình duyệt tìm AnimeVietSub, copy bất kỳ link nào (trang chủ hoặc link tập phim) rồi dán vào đây:
            </label>
            <div className="flex flex-col sm:flex-row gap-2">
              <div className="relative flex-1">
                <input
                  type="text"
                  value={pastedLink}
                  onChange={(e) => setPastedLink(e.target.value)}
                  placeholder="Ví dụ: https://animevietsub.zone hoặc dán cả link bài phim..."
                  className="w-full rounded-xl bg-zinc-950 border border-zinc-700 pl-3 pr-20 py-2 text-xs sm:text-sm text-zinc-100 placeholder:text-zinc-500 focus:outline-none focus:border-violet-500"
                />
                <button
                  type="button"
                  onClick={handlePasteFromClipboard}
                  className="absolute right-1.5 top-1/2 -translate-y-1/2 flex items-center gap-1 rounded-lg bg-zinc-800 hover:bg-zinc-700 px-2 py-1 text-[11px] text-zinc-200"
                >
                  <ClipboardPaste className="w-3 h-3" />
                  Dán
                </button>
              </div>
              <button
                type="submit"
                disabled={updatingDomain || !pastedLink.trim()}
                className="rounded-xl bg-violet-600 hover:bg-violet-500 disabled:opacity-50 px-4 py-2 text-xs sm:text-sm font-semibold text-white transition-colors shrink-0"
              >
                {updatingDomain ? "Đang kiểm tra..." : "Lưu & Kết nối"}
              </button>
              <button
                type="button"
                onClick={onOpenSettings}
                className="rounded-xl bg-zinc-800 hover:bg-zinc-700 px-3 py-2 text-xs text-zinc-200 shrink-0"
              >
                Cài đặt DoH / Cookie
              </button>
            </div>
          </form>

          {domainFeedback && (
            <div
              className={`flex items-center gap-2 rounded-lg px-3 py-2 text-xs ${
                domainFeedback.ok
                  ? "bg-emerald-950/60 text-emerald-300 border border-emerald-700/50"
                  : "bg-rose-950/60 text-rose-300 border border-rose-700/50"
              }`}
            >
              {domainFeedback.ok ? (
                <CheckCircle2 className="w-4 h-4 shrink-0" />
              ) : (
                <AlertCircle className="w-4 h-4 shrink-0" />
              )}
              <span>{domainFeedback.text}</span>
            </div>
          )}
        </div>
      )}

      {/* Hero Banner */}
      {featured && (
        <div
          onClick={() => onSelectAnime(featured.id)}
          className="cursor-pointer group relative rounded-2xl overflow-hidden border border-zinc-800 bg-zinc-900 h-52 sm:h-64 md:h-72"
        >
          <img
            src={featured.poster_url}
            alt={featured.title}
            referrerPolicy="no-referrer"
            className="h-full w-full object-cover opacity-45 blur-[1px] scale-105 group-hover:scale-110 transition-transform duration-500"
          />
          <div className="absolute inset-0 bg-gradient-to-r from-black via-black/75 to-transparent" />
          <div className="absolute inset-0 flex items-center p-5 sm:p-8 gap-5">
            <img
              src={featured.poster_url}
              alt={featured.title}
              referrerPolicy="no-referrer"
              className="hidden sm:block h-44 md:h-52 aspect-[2/3] object-cover rounded-xl shadow-2xl border border-white/10"
            />
            <div className="max-w-xl space-y-2.5">
              <span className="inline-flex items-center gap-1 rounded-full bg-violet-600/90 px-2.5 py-0.5 text-[11px] font-semibold text-white">
                <Sparkles className="w-3 h-3" /> Đề cử nổi bật
              </span>
              <h2 className="text-lg sm:text-2xl md:text-3xl font-bold text-white line-clamp-2">
                {featured.title}
              </h2>
              <p className="text-xs sm:text-sm text-zinc-300">
                {[
                  featured.latest_ep ? `Mới nhất: ${featured.latest_ep}` : null,
                  featured.rating ? `Đánh giá: ${featured.rating.toFixed(1)}★` : null,
                  featured.year,
                ]
                  .filter(Boolean)
                  .join(" • ")}
              </p>
              <button
                type="button"
                className="inline-flex items-center gap-2 rounded-xl bg-violet-600 hover:bg-violet-500 px-4 py-2 text-xs sm:text-sm font-semibold text-white shadow-lg"
              >
                <Play className="w-4 h-4 fill-white" />
                Xem ngay
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Tiếp tục xem (Continue Watching) */}
      {data && data.continue_watching.length > 0 && (
        <section className="space-y-3">
          <div className="flex items-center gap-2">
            <Clock className="w-4 h-4 text-violet-400" />
            <h2 className="text-base font-bold text-zinc-100">Tiếp tục xem</h2>
          </div>
          <div className="flex gap-3 overflow-x-auto no-scrollbar pb-1">
            {data.continue_watching.map((item) => {
              const pct =
                item.duration_sec > 0
                  ? Math.min(100, Math.round((item.position_sec / item.duration_sec) * 100))
                  : 0;
              const mins = Math.floor(item.position_sec / 60);
              const secs = item.position_sec % 60;

              return (
                <button
                  key={`${item.anime_id}-${item.ep_id}`}
                  type="button"
                  onClick={() => onResumeWatch(item)}
                  className="shrink-0 w-60 rounded-xl bg-zinc-900 border border-zinc-800 hover:border-violet-500/60 p-2.5 flex items-center gap-3 text-left transition-all"
                >
                  <img
                    src={item.poster_url}
                    alt={item.title}
                    referrerPolicy="no-referrer"
                    className="w-12 h-16 object-cover rounded-lg bg-zinc-800 shrink-0"
                  />
                  <div className="min-w-0 flex-1 space-y-1">
                    <p className="text-xs font-semibold text-zinc-100 truncate">
                      {item.title}
                    </p>
                    <p className="text-[11px] text-violet-300">
                      Tập {item.ep_name} • {mins}:{secs.toString().padStart(2, "0")}
                    </p>
                    <div className="h-1.5 w-full rounded-full bg-zinc-800 overflow-hidden">
                      <div
                        className="h-full bg-violet-500 rounded-full"
                        style={{ width: `${pct || 25}%` }}
                      />
                    </div>
                  </div>
                </button>
              );
            })}
          </div>
        </section>
      )}

      {/* Skeleton khi đang tải */}
      {loading && (
        <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-6 gap-3">
          {Array.from({ length: 12 }).map((_, idx) => (
            <div
              key={idx}
              className="aspect-[2/3] rounded-xl bg-zinc-900 animate-pulse border border-zinc-800"
            />
          ))}
        </div>
      )}

      {/* Mới cập nhật */}
      {!loading && data && data.recent.length > 0 && (
        <section className="space-y-3">
          <div className="flex items-center gap-2">
            <Sparkles className="w-4 h-4 text-emerald-400" />
            <h2 className="text-base font-bold text-zinc-100">Mới cập nhật</h2>
          </div>
          <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-6 gap-3">
            {data.recent.map((anime: AnimeItem) => (
              <AnimeCard key={anime.id} item={anime} onSelect={onSelectAnime} />
            ))}
          </div>
        </section>
      )}

      {/* Thịnh hành trong mùa */}
      {!loading && data && data.trending.length > 0 && (
        <section className="space-y-3">
          <div className="flex items-center gap-2">
            <Flame className="w-4 h-4 text-orange-400" />
            <h2 className="text-base font-bold text-zinc-100">Thịnh hành & Đề cử</h2>
          </div>
          <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-6 gap-3">
            {data.trending.map((anime: AnimeItem) => (
              <AnimeCard key={anime.id} item={anime} onSelect={onSelectAnime} />
            ))}
          </div>
        </section>
      )}
    </div>
  );
};

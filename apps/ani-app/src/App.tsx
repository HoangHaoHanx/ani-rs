import React, { useEffect, useState } from "react";
import {
  Home as HomeIcon,
  Search as SearchIcon,
  Bookmark,
  Settings as SettingsIcon,
  Tv2,
} from "lucide-react";
import {
  api,
  verifyOrRestartProxy,
  type AnimeDetail,
  type AnimeItem,
  type Episode,
  type WatchProgress,
} from "./lib/tauri";
import { Home } from "./pages/Home";
import { Search } from "./pages/Search";
import { Detail } from "./pages/Detail";
import { Player } from "./pages/Player";
import { Settings } from "./pages/Settings";
import { AnimeCard } from "./components/AnimeCard";

type TabName = "home" | "search" | "bookmarks" | "settings";

type RouteState =
  | { name: TabName }
  | { name: "detail"; animeId: string }
  | {
      name: "player";
      detail: AnimeDetail;
      episode: Episode;
      resumeSec: number;
    };

export const App: React.FC = () => {
  const [route, setRoute] = useState<RouteState>({ name: "home" });
  const [bookmarks, setBookmarks] = useState<AnimeItem[]>([]);
  const [bookmarksLoading, setBookmarksLoading] = useState(false);

  // Android Lifecycle (Đặc tả Mục 5.A.3): tự động kiểm tra & khôi phục Local HLS Proxy khi resume
  useEffect(() => {
    const onVisibilityChange = () => {
      if (document.visibilityState === "visible") {
        verifyOrRestartProxy().catch(() => {});
      }
    };
    document.addEventListener("visibilitychange", onVisibilityChange);
    return () => document.removeEventListener("visibilitychange", onVisibilityChange);
  }, []);

  useEffect(() => {
    if (route.name === "bookmarks") {
      setBookmarksLoading(true);
      api
        .getBookmarks()
        .then(setBookmarks)
        .catch(() => setBookmarks([]))
        .finally(() => setBookmarksLoading(false));
    }
  }, [route.name]);

  const handleResumeWatch = async (progress: WatchProgress) => {
    try {
      const detail = await api.getAnimeDetail(progress.anime_id);
      const ep =
        detail.episodes.find((e) => e.id === progress.ep_id) ??
        detail.episodes[0];
      if (ep) {
        setRoute({
          name: "player",
          detail,
          episode: ep,
          resumeSec: progress.position_sec,
        });
      } else {
        setRoute({ name: "detail", animeId: progress.anime_id });
      }
    } catch {
      setRoute({ name: "detail", animeId: progress.anime_id });
    }
  };

  const activeTab =
    route.name === "detail" || route.name === "player" ? "home" : route.name;

  return (
    <div className="min-h-screen flex flex-col bg-[#09090f] text-zinc-100">
      {/* Header trên Desktop & Mobile */}
      <header className="sticky top-0 z-30 border-b border-zinc-800/80 bg-[#09090f]/90 backdrop-blur-md">
        <div className="max-w-7xl mx-auto px-4 h-14 flex items-center justify-between">
          <button
            type="button"
            onClick={() => setRoute({ name: "home" })}
            className="flex items-center gap-2.5 text-left"
          >
            <div className="rounded-xl bg-gradient-to-br from-violet-600 to-fuchsia-600 p-2 shadow-md shadow-violet-900/40">
              <Tv2 className="w-4 h-4 text-white" />
            </div>
            <div>
              <span className="text-base font-extrabold tracking-tight text-white">
                ani-rs
              </span>
              <span className="ml-1.5 inline-block rounded-md bg-amber-500/20 border border-amber-500/40 px-1.5 py-0.5 text-[10px] font-bold uppercase tracking-wider text-amber-300">
                Beta
              </span>
              <span className="ml-1.5 hidden sm:inline-block rounded-md bg-zinc-800 px-1.5 py-0.5 text-[10px] font-medium text-zinc-400">
                v0.1.2-beta.1
              </span>
            </div>
          </button>

          {/* Điều hướng Desktop */}
          <nav className="hidden sm:flex items-center gap-1">
            {[
              { id: "home", label: "Trang chủ", icon: HomeIcon },
              { id: "search", label: "Tìm kiếm", icon: SearchIcon },
              { id: "bookmarks", label: "Tủ phim", icon: Bookmark },
              { id: "settings", label: "Cài đặt", icon: SettingsIcon },
            ].map((tab) => {
              const Icon = tab.icon;
              const isCurrent = activeTab === tab.id;
              return (
                <button
                  key={tab.id}
                  type="button"
                  onClick={() =>
                    setRoute({
                      name: tab.id as "home" | "search" | "bookmarks" | "settings",
                    })
                  }
                  className={`inline-flex items-center gap-1.5 rounded-xl px-3.5 py-1.5 text-xs font-semibold transition-colors ${
                    isCurrent
                      ? "bg-violet-600 text-white"
                      : "text-zinc-400 hover:text-zinc-100 hover:bg-zinc-900"
                  }`}
                >
                  <Icon className="w-3.5 h-3.5" />
                  {tab.label}
                </button>
              );
            })}
          </nav>
        </div>
      </header>

      {/* Nội dung trang chính */}
      <main className="flex-1 max-w-7xl w-full mx-auto px-4 pt-4 pb-20 sm:pb-8">
        {route.name === "home" && (
          <Home
            onSelectAnime={(animeId) => setRoute({ name: "detail", animeId })}
            onResumeWatch={handleResumeWatch}
            onOpenSettings={() => setRoute({ name: "settings" })}
          />
        )}

        {route.name === "search" && (
          <Search
            onSelectAnime={(animeId) => setRoute({ name: "detail", animeId })}
          />
        )}

        {route.name === "bookmarks" && (
          <div className="space-y-4">
            <h1 className="text-lg font-bold text-white">
              Tủ phim đã lưu ({bookmarks.length})
            </h1>
            {bookmarksLoading ? (
              <p className="text-xs text-zinc-400">Đang tải tủ phim...</p>
            ) : bookmarks.length === 0 ? (
              <div className="rounded-2xl border border-zinc-800 bg-zinc-900/50 p-10 text-center text-sm text-zinc-400">
                Chưa có anime nào trong Tủ phim. Hãy mở một bộ phim rồi bấm "Lưu Tủ phim".
              </div>
            ) : (
              <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-6 gap-3">
                {bookmarks.map((item) => (
                  <AnimeCard
                    key={item.id}
                    item={item}
                    onSelect={(animeId) => setRoute({ name: "detail", animeId })}
                  />
                ))}
              </div>
            )}
          </div>
        )}

        {route.name === "detail" && (
          <Detail
            animeId={route.animeId}
            onBack={() => setRoute({ name: "home" })}
            onPlayEpisode={(detail, episode, resumeSec) =>
              setRoute({ name: "player", detail, episode, resumeSec })
            }
          />
        )}

        {route.name === "player" && (
          <Player
            detail={route.detail}
            episode={route.episode}
            initialPositionSec={route.resumeSec}
            onBackToDetail={() =>
              setRoute({ name: "detail", animeId: route.detail.id })
            }
            onChangeEpisode={(nextEp) =>
              setRoute({
                name: "player",
                detail: route.detail,
                episode: nextEp,
                resumeSec: 0,
              })
            }
          />
        )}

        {route.name === "settings" && <Settings />}
      </main>

      {/* Thanh điều hướng dưới cùng cho Mobile / Android */}
      <nav className="sm:hidden fixed bottom-0 inset-x-0 z-30 border-t border-zinc-800 bg-[#09090f]/95 backdrop-blur-md pb-[env(safe-area-inset-bottom)]">
        <div className="grid grid-cols-4 h-14">
          {[
            { id: "home", label: "Trang chủ", icon: HomeIcon },
            { id: "search", label: "Tìm kiếm", icon: SearchIcon },
            { id: "bookmarks", label: "Tủ phim", icon: Bookmark },
            { id: "settings", label: "Cài đặt", icon: SettingsIcon },
          ].map((tab) => {
            const Icon = tab.icon;
            const isCurrent = activeTab === tab.id;
            return (
              <button
                key={tab.id}
                type="button"
                onClick={() =>
                  setRoute({
                    name: tab.id as "home" | "search" | "bookmarks" | "settings",
                  })
                }
                className={`flex flex-col items-center justify-center gap-0.5 text-[11px] font-medium ${
                  isCurrent ? "text-violet-400" : "text-zinc-400"
                }`}
              >
                <Icon className="w-4 h-4" />
                <span>{tab.label}</span>
              </button>
            );
          })}
        </div>
      </nav>
    </div>
  );
};

export default App;

import React, { useMemo, useState } from "react";
import { Play, Search } from "lucide-react";
import type { Episode } from "../lib/tauri";

interface EpisodeGridProps {
  episodes: Episode[];
  activeEpId?: string;
  lastWatchedEpId?: string;
  onSelectEpisode: (episode: Episode) => void;
}

const CHUNK_SIZE = 50;

export const EpisodeGrid: React.FC<EpisodeGridProps> = ({
  episodes,
  activeEpId,
  lastWatchedEpId,
  onSelectEpisode,
}) => {
  const [chunkIndex, setChunkIndex] = useState(0);
  const [filterText, setFilterText] = useState("");

  const chunks = useMemo(() => {
    const res: { label: string; list: Episode[] }[] = [];
    for (let i = 0; i < episodes.length; i += CHUNK_SIZE) {
      const slice = episodes.slice(i, i + CHUNK_SIZE);
      const first = slice[0]?.name ?? String(i + 1);
      const last = slice[slice.length - 1]?.name ?? String(i + slice.length);
      res.push({ label: `${first} - ${last}`, list: slice });
    }
    return res;
  }, [episodes]);

  const visibleEpisodes = useMemo(() => {
    if (filterText.trim()) {
      const q = filterText.trim().toLowerCase();
      return episodes.filter(
        (ep) =>
          ep.name.toLowerCase().includes(q) || ep.slug.toLowerCase().includes(q)
      );
    }
    return chunks[chunkIndex]?.list ?? episodes;
  }, [episodes, chunks, chunkIndex, filterText]);

  if (episodes.length === 0) {
    return (
      <div className="rounded-xl border border-zinc-800 bg-zinc-900/50 p-6 text-center text-sm text-zinc-400">
        Chưa có tập phim nào được cập nhật cho bộ này.
      </div>
    );
  }

  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h3 className="text-sm font-semibold text-zinc-200">
          Danh sách tập ({episodes.length} tập)
        </h3>

        {episodes.length > 20 && (
          <div className="relative">
            <Search className="w-3.5 h-3.5 text-zinc-400 absolute left-2.5 top-1/2 -translate-y-1/2" />
            <input
              type="text"
              value={filterText}
              onChange={(e) => setFilterText(e.target.value)}
              placeholder="Tìm số tập..."
              className="w-36 sm:w-44 rounded-lg bg-zinc-900 border border-zinc-800 pl-8 pr-2.5 py-1 text-xs text-zinc-100 placeholder:text-zinc-500 focus:outline-none focus:border-violet-500"
            />
          </div>
        )}
      </div>

      {chunks.length > 1 && !filterText.trim() && (
        <div className="flex gap-1.5 overflow-x-auto no-scrollbar pb-1">
          {chunks.map((chunk, idx) => (
            <button
              key={chunk.label}
              type="button"
              onClick={() => setChunkIndex(idx)}
              className={`shrink-0 rounded-lg px-3 py-1 text-xs font-medium transition-colors ${
                idx === chunkIndex
                  ? "bg-violet-600 text-white"
                  : "bg-zinc-900 text-zinc-400 border border-zinc-800 hover:text-zinc-200"
              }`}
            >
              {chunk.label}
            </button>
          ))}
        </div>
      )}

      <div className="grid grid-cols-4 sm:grid-cols-6 md:grid-cols-8 lg:grid-cols-10 gap-2">
        {visibleEpisodes.map((ep) => {
          const isActive = ep.id === activeEpId;
          const isLastWatched = ep.id === lastWatchedEpId;

          return (
            <button
              key={ep.id}
              type="button"
              onClick={() => onSelectEpisode(ep)}
              className={`flex items-center justify-center gap-1 rounded-lg px-2.5 py-2 text-xs font-semibold transition-all active:scale-95 ${
                isActive
                  ? "bg-violet-600 text-white ring-2 ring-violet-400/50 shadow-md"
                  : isLastWatched
                  ? "bg-amber-500/20 text-amber-300 border border-amber-500/50"
                  : "bg-zinc-900 text-zinc-200 border border-zinc-800 hover:border-violet-500/50 hover:bg-zinc-800"
              }`}
            >
              {isActive && <Play className="w-3 h-3 fill-current shrink-0" />}
              <span className="truncate">{ep.name}</span>
            </button>
          );
        })}
      </div>
    </div>
  );
};

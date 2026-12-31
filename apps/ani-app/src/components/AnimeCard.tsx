import React, { useState } from "react";
import { Star, Play } from "lucide-react";
import type { AnimeItem } from "../lib/tauri";

interface AnimeCardProps {
  item: AnimeItem;
  onSelect: (animeId: string) => void;
}

export const AnimeCard: React.FC<AnimeCardProps> = ({ item, onSelect }) => {
  const [imgError, setImgError] = useState(false);

  return (
    <button
      type="button"
      onClick={() => onSelect(item.id)}
      className="group relative flex flex-col text-left rounded-xl overflow-hidden bg-zinc-900/80 border border-zinc-800/80 hover:border-violet-500/60 transition-all duration-200 active:scale-[0.98]"
    >
      <div className="relative aspect-[2/3] w-full overflow-hidden bg-zinc-800">
        {!imgError && item.poster_url ? (
          <img
            src={item.poster_url}
            alt={item.title}
            loading="lazy"
            referrerPolicy="no-referrer"
            onError={() => setImgError(true)}
            className="h-full w-full object-cover transition-transform duration-300 group-hover:scale-105"
          />
        ) : (
          <div className="flex h-full w-full items-center justify-center bg-gradient-to-br from-violet-950 to-zinc-900 p-3 text-center text-xs text-zinc-400">
            {item.title}
          </div>
        )}

        <div className="absolute inset-0 bg-gradient-to-t from-black/85 via-black/15 to-transparent opacity-80 group-hover:opacity-95 transition-opacity" />

        {item.latest_ep && (
          <span className="absolute top-2 left-2 rounded-md bg-violet-600/95 px-2 py-0.5 text-[11px] font-semibold text-white shadow-sm">
            {item.latest_ep.toLowerCase().includes("tập") || item.latest_ep === "Full"
              ? item.latest_ep
              : `Tập ${item.latest_ep}`}
          </span>
        )}

        {item.rating !== null && item.rating > 0 && (
          <span className="absolute top-2 right-2 flex items-center gap-0.5 rounded-md bg-black/75 backdrop-blur-sm px-1.5 py-0.5 text-[11px] font-medium text-amber-400">
            <Star className="w-3 h-3 fill-amber-400" />
            {item.rating.toFixed(1)}
          </span>
        )}

        <div className="absolute inset-0 flex items-center justify-center opacity-0 group-hover:opacity-100 transition-opacity">
          <div className="rounded-full bg-violet-600/90 p-3 text-white shadow-lg">
            <Play className="w-5 h-5 fill-white ml-0.5" />
          </div>
        </div>
      </div>

      <div className="p-2.5 flex-1 flex flex-col justify-between">
        <h3 className="text-xs sm:text-sm font-semibold text-zinc-100 line-clamp-2 leading-snug group-hover:text-violet-300 transition-colors">
          {item.title}
        </h3>
        {(item.year || item.alt_title) && (
          <p className="mt-1 text-[11px] text-zinc-400 truncate">
            {[item.year, item.alt_title].filter(Boolean).join(" • ")}
          </p>
        )}
      </div>
    </button>
  );
};

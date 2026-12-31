import React, { useEffect, useState } from "react";
import { Search as SearchIcon, Loader2, ChevronLeft, ChevronRight } from "lucide-react";
import { api, type AnimeItem } from "../lib/tauri";
import { AnimeCard } from "../components/AnimeCard";

interface SearchProps {
  onSelectAnime: (animeId: string) => void;
}

const QUICK_SUGGESTIONS = [
  "One Piece",
  "Frieren",
  "Conan",
  "Jujutsu Kaisen",
  "Kimetsu no Yaiba",
  "Solo Leveling",
  "Doraemon",
];

export const Search: React.FC<SearchProps> = ({ onSelectAnime }) => {
  const [query, setQuery] = useState("");
  const [debouncedQuery, setDebouncedQuery] = useState("");
  const [page, setPage] = useState(1);
  const [results, setResults] = useState<AnimeItem[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // Debounce 400ms theo đặc tả Mục 2
  useEffect(() => {
    const timer = window.setTimeout(() => {
      setDebouncedQuery(query.trim());
      setPage(1);
    }, 400);
    return () => window.clearTimeout(timer);
  }, [query]);

  useEffect(() => {
    if (!debouncedQuery) {
      setResults([]);
      setError(null);
      return;
    }

    let cancelled = false;
    setLoading(true);
    setError(null);

    api
      .searchAnime(debouncedQuery, page)
      .then((list) => {
        if (!cancelled) setResults(list);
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
  }, [debouncedQuery, page]);

  return (
    <div className="space-y-5 pb-8">
      <div className="space-y-3">
        <div className="relative">
          <SearchIcon className="w-5 h-5 text-zinc-400 absolute left-3.5 top-1/2 -translate-y-1/2" />
          <input
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            autoFocus
            placeholder="Nhập tên anime tiếng Việt, Nhật hoặc Anh..."
            className="w-full rounded-2xl bg-zinc-900 border border-zinc-800 pl-11 pr-4 py-3 text-sm text-zinc-100 placeholder:text-zinc-500 focus:outline-none focus:border-violet-500"
          />
          {loading && (
            <Loader2 className="w-4 h-4 text-violet-400 animate-spin absolute right-4 top-1/2 -translate-y-1/2" />
          )}
        </div>

        <div className="flex flex-wrap gap-1.5">
          {QUICK_SUGGESTIONS.map((kw) => (
            <button
              key={kw}
              type="button"
              onClick={() => setQuery(kw)}
              className="rounded-full bg-zinc-900 hover:bg-zinc-800 border border-zinc-800 px-3 py-1 text-xs text-zinc-300 transition-colors"
            >
              {kw}
            </button>
          ))}
        </div>
      </div>

      {error && (
        <div className="rounded-xl border border-rose-700/50 bg-rose-950/40 p-4 text-xs text-rose-200">
          {error}
        </div>
      )}

      {!loading && debouncedQuery && results.length === 0 && !error && (
        <div className="rounded-xl border border-zinc-800 bg-zinc-900/50 p-8 text-center text-sm text-zinc-400">
          Không tìm thấy kết quả nào cho "{debouncedQuery}".
        </div>
      )}

      {results.length > 0 && (
        <>
          <div className="grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-6 gap-3">
            {results.map((item) => (
              <AnimeCard key={item.id} item={item} onSelect={onSelectAnime} />
            ))}
          </div>

          <div className="flex items-center justify-center gap-3 pt-2">
            <button
              type="button"
              disabled={page <= 1 || loading}
              onClick={() => setPage((p) => Math.max(1, p - 1))}
              className="flex items-center gap-1 rounded-xl bg-zinc-900 border border-zinc-800 disabled:opacity-40 px-3.5 py-2 text-xs font-medium text-zinc-200"
            >
              <ChevronLeft className="w-4 h-4" /> Trang trước
            </button>
            <span className="text-xs text-zinc-400">Trang {page}</span>
            <button
              type="button"
              disabled={results.length < 12 || loading}
              onClick={() => setPage((p) => p + 1)}
              className="flex items-center gap-1 rounded-xl bg-zinc-900 border border-zinc-800 disabled:opacity-40 px-3.5 py-2 text-xs font-medium text-zinc-200"
            >
              Trang tiếp <ChevronRight className="w-4 h-4" />
            </button>
          </div>
        </>
      )}
    </div>
  );
};

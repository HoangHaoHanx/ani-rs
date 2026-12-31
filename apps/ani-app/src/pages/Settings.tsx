import React, { useEffect, useState } from "react";
import {
  Globe,
  Shield,
  Tv,
  ClipboardPaste,
  CheckCircle2,
  AlertTriangle,
  Save,
  RotateCcw,
  Activity,
  ChevronDown,
  ChevronUp,
} from "lucide-react";
import {
  api,
  type AppSettings,
  type DomainStatus,
} from "../lib/tauri";

export const Settings: React.FC = () => {
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [proxyPort, setProxyPort] = useState<number | null>(null);
  const [saving, setSaving] = useState(false);
  const [testing, setTesting] = useState(false);
  const [testResult, setTestResult] = useState<DomainStatus | null>(null);
  const [saveMessage, setSaveMessage] = useState<string | null>(null);
  const [showAdvanced, setShowAdvanced] = useState(false);

  useEffect(() => {
    api.getSettings().then(setSettings).catch(() => {});
    api.ensureProxyAlive().then(setProxyPort).catch(() => {});
  }, []);

  const handlePasteClipboard = async () => {
    if (!settings) return;
    try {
      const text = await navigator.clipboard.readText();
      if (text) {
        setSettings({ ...settings, custom_domain: text.trim() });
      }
    } catch {
      // ignore clipboard permission error
    }
  };

  const handleTestDomain = async () => {
    if (!settings) return;
    const target = settings.custom_domain.trim() || "https://animevietsub.zone";
    setTesting(true);
    setTestResult(null);
    try {
      const res = await api.testDomainConnection(target);
      setTestResult(res);
    } catch (err) {
      setTestResult({
        url: target,
        normalized_origin: target,
        reachable: false,
        fingerprint_valid: false,
        anti_bot_detected: false,
        redirected_to: null,
        latency_ms: 0,
        status_code: null,
        message: err instanceof Error ? err.message : String(err),
      });
    } finally {
      setTesting(false);
    }
  };

  const handleSave = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!settings) return;
    setSaving(true);
    setSaveMessage(null);
    try {
      await api.updateSettings(settings);
      const refreshed = await api.getSettings();
      setSettings(refreshed);
      setSaveMessage("Đã lưu cài đặt thành công!");
      window.setTimeout(() => setSaveMessage(null), 3000);
    } catch (err) {
      setSaveMessage(
        `Lỗi lưu cài đặt: ${err instanceof Error ? err.message : String(err)}`
      );
    } finally {
      setSaving(false);
    }
  };

  if (!settings) {
    return (
      <div className="py-16 text-center text-xs text-zinc-400">
        Đang tải cấu hình hệ thống...
      </div>
    );
  }

  return (
    <form onSubmit={handleSave} className="max-w-2xl mx-auto space-y-6 pb-10">
      <div className="flex items-center justify-between">
        <div>
          <h1 className="text-lg sm:text-xl font-bold text-white">
            Cài đặt & Cập nhật Nguồn
          </h1>
          <p className="text-xs text-zinc-400 mt-0.5">
            Tự động dò tên miền 4 lớp, DNS-over-HTTPS và Local HLS Proxy
          </p>
        </div>

        <div className="flex items-center gap-1.5 rounded-full bg-emerald-950/60 border border-emerald-700/50 px-3 py-1 text-[11px] text-emerald-300">
          <Activity className="w-3.5 h-3.5" />
          Proxy: {proxyPort ? `127.0.0.1:${proxyPort}` : "Đang kiểm tra"}
        </div>
      </div>

      {/* 1. Cập nhật Link / Domain AnimeVietSub */}
      <section className="rounded-2xl bg-zinc-900/90 border border-zinc-800 p-4 sm:p-5 space-y-4">
        <div className="flex items-center gap-2 text-sm font-semibold text-zinc-100">
          <Globe className="w-4 h-4 text-violet-400" />
          <h2>Tên miền AnimeVietSub (Tự động hoặc Dán link mới)</h2>
        </div>

        <p className="text-xs text-zinc-400 leading-relaxed">
          Mặc định ứng dụng tự cập nhật tên miền mới qua feed GitHub & theo dõi chuyển hướng 301/302. Khi web đổi tên miền mà feed chưa kịp cập nhật, bạn chỉ cần lên trình duyệt tìm link AnimeVietSub mới, <strong>copy bất kỳ đường dẫn nào</strong> rồi dán vào ô dưới đây (để trống nếu muốn dùng lại chế độ tự động).
        </p>

        <div className="space-y-2">
          <div className="flex flex-col sm:flex-row gap-2">
            <div className="relative flex-1">
              <input
                type="text"
                value={settings.custom_domain}
                onChange={(e) =>
                  setSettings({ ...settings, custom_domain: e.target.value })
                }
                placeholder="Để trống = Tự động dò, hoặc dán link mới (vd: https://animevietsub.zone)"
                className="w-full rounded-xl bg-zinc-950 border border-zinc-700 pl-3 pr-20 py-2.5 text-xs sm:text-sm text-zinc-100 placeholder:text-zinc-500 focus:outline-none focus:border-violet-500"
              />
              <button
                type="button"
                onClick={handlePasteClipboard}
                className="absolute right-1.5 top-1/2 -translate-y-1/2 flex items-center gap-1 rounded-lg bg-zinc-800 hover:bg-zinc-700 px-2.5 py-1 text-[11px] text-zinc-200"
              >
                <ClipboardPaste className="w-3 h-3" /> Dán
              </button>
            </div>

            <button
              type="button"
              onClick={handleTestDomain}
              disabled={testing}
              className="rounded-xl bg-zinc-800 hover:bg-zinc-700 border border-zinc-700 px-4 py-2.5 text-xs font-semibold text-zinc-100 shrink-0"
            >
              {testing ? "Đang kiểm tra..." : "Kiểm tra kết nối"}
            </button>

            {settings.custom_domain && (
              <button
                type="button"
                onClick={() => setSettings({ ...settings, custom_domain: "" })}
                title="Quay về tự động dò tên miền"
                className="inline-flex items-center justify-center gap-1 rounded-xl bg-zinc-800 hover:bg-zinc-700 px-3 py-2.5 text-xs text-zinc-300 shrink-0"
              >
                <RotateCcw className="w-3.5 h-3.5" /> Tự dò
              </button>
            )}
          </div>
        </div>

        {testResult && (
          <div
            className={`rounded-xl p-3.5 text-xs space-y-1 border ${
              testResult.fingerprint_valid
                ? "bg-emerald-950/50 border-emerald-700/50 text-emerald-200"
                : "bg-amber-950/50 border-amber-700/50 text-amber-200"
            }`}
          >
            <div className="flex items-center gap-2 font-semibold">
              {testResult.fingerprint_valid ? (
                <CheckCircle2 className="w-4 h-4 text-emerald-400 shrink-0" />
              ) : (
                <AlertTriangle className="w-4 h-4 text-amber-400 shrink-0" />
              )}
              <span>
                Origin chuẩn hóa: {testResult.normalized_origin}{" "}
                {testResult.status_code ? `(HTTP ${testResult.status_code})` : ""}
              </span>
            </div>
            <p className="text-zinc-300">{testResult.message}</p>
          </div>
        )}
      </section>

      {/* 2. DNS-over-HTTPS (DoH) vượt chặn nhà mạng */}
      <section className="rounded-2xl bg-zinc-900/90 border border-zinc-800 p-4 sm:p-5 space-y-4">
        <div className="flex items-center justify-between">
          <div className="flex items-center gap-2 text-sm font-semibold text-zinc-100">
            <Shield className="w-4 h-4 text-emerald-400" />
            <h2>DNS-over-HTTPS (Vượt chặn DNS nhà mạng)</h2>
          </div>

          <label className="inline-flex items-center cursor-pointer">
            <input
              type="checkbox"
              checked={settings.enable_doh}
              onChange={(e) =>
                setSettings({ ...settings, enable_doh: e.target.checked })
              }
              className="sr-only peer"
            />
            <div className="w-10 h-5 bg-zinc-700 rounded-full peer peer-checked:bg-violet-600 relative transition-colors after:content-[''] after:absolute after:top-0.5 after:left-0.5 after:bg-white after:rounded-full after:h-4 after:w-4 after:transition-all peer-checked:after:translate-x-5" />
          </label>
        </div>

        <div className="grid grid-cols-2 gap-2.5">
          {[
            { id: "cloudflare", label: "Cloudflare DoH (1.1.1.1)" },
            { id: "google", label: "Google DoH (8.8.8.8)" },
          ].map((opt) => (
            <button
              key={opt.id}
              type="button"
              disabled={!settings.enable_doh}
              onClick={() => setSettings({ ...settings, doh_provider: opt.id })}
              className={`rounded-xl border px-3 py-2.5 text-xs font-medium transition-colors disabled:opacity-40 ${
                settings.doh_provider === opt.id
                  ? "bg-violet-600/20 border-violet-500 text-violet-200"
                  : "bg-zinc-950 border-zinc-800 text-zinc-400"
              }`}
            >
              {opt.label}
            </button>
          ))}
        </div>
      </section>

      {/* 3. Chế độ phát Video */}
      <section className="rounded-2xl bg-zinc-900/90 border border-zinc-800 p-4 sm:p-5 space-y-4">
        <div className="flex items-center gap-2 text-sm font-semibold text-zinc-100">
          <Tv className="w-4 h-4 text-amber-400" />
          <h2>Chế độ phát Video</h2>
        </div>

        <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
          <button
            type="button"
            onClick={() => setSettings({ ...settings, player_mode: "in_app" })}
            className={`rounded-xl border p-3 text-left space-y-1 transition-colors ${
              settings.player_mode === "in_app"
                ? "bg-violet-600/20 border-violet-500 text-white"
                : "bg-zinc-950 border-zinc-800 text-zinc-400"
            }`}
          >
            <p className="text-xs font-semibold">Trong ứng dụng (hls.js)</p>
            <p className="text-[11px] text-zinc-400">
              Phát trực tiếp qua Local Proxy, tự lưu tiến độ xem mỗi 10 giây.
            </p>
          </button>

          <button
            type="button"
            onClick={() => setSettings({ ...settings, player_mode: "external" })}
            className={`rounded-xl border p-3 text-left space-y-1 transition-colors ${
              settings.player_mode === "external"
                ? "bg-violet-600/20 border-violet-500 text-white"
                : "bg-zinc-950 border-zinc-800 text-zinc-400"
            }`}
          >
            <p className="text-xs font-semibold">Trình phát ngoài (mpv / VLC)</p>
            <p className="text-[11px] text-zinc-400">
              Gửi Android Intent mở mpv-android, VLC hoặc MX Player.
            </p>
          </button>
        </div>

        {settings.player_mode === "external" && (
          <div className="space-y-1.5">
            <label className="block text-xs text-zinc-400">
              Ứng dụng phát ưu tiên trên Android:
            </label>
            <select
              value={settings.external_player_pkg}
              onChange={(e) =>
                setSettings({ ...settings, external_player_pkg: e.target.value })
              }
              className="w-full rounded-xl bg-zinc-950 border border-zinc-800 px-3 py-2 text-xs text-zinc-200 focus:outline-none focus:border-violet-500"
            >
              <option value="is.xyz.mpv">mpv-android (is.xyz.mpv)</option>
              <option value="org.videolan.vlc">VLC for Android (org.videolan.vlc)</option>
              <option value="com.mxtech.videoplayer.ad">MX Player</option>
              <option value="auto">Luôn hỏi / Mặc định hệ thống</option>
            </select>
          </div>
        )}
      </section>

      {/* 4. Nâng cao (Cookie trình duyệt & Remote domains.json) */}
      <section className="rounded-2xl bg-zinc-900/90 border border-zinc-800 p-4 sm:p-5 space-y-3">
        <button
          type="button"
          onClick={() => setShowAdvanced((v) => !v)}
          className="w-full flex items-center justify-between text-xs font-semibold text-zinc-300"
        >
          <span>Tùy chọn nâng cao (Cookie trình duyệt & URL domains.json)</span>
          {showAdvanced ? (
            <ChevronUp className="w-4 h-4" />
          ) : (
            <ChevronDown className="w-4 h-4" />
          )}
        </button>

        {showAdvanced && (
          <div className="space-y-3 pt-2 border-t border-zinc-800">
            <div className="space-y-1">
              <label className="block text-xs text-zinc-400">
                Link Remote domains.json (GitHub Raw):
              </label>
              <input
                type="text"
                value={settings.remote_domains_url}
                onChange={(e) =>
                  setSettings({ ...settings, remote_domains_url: e.target.value })
                }
                className="w-full rounded-xl bg-zinc-950 border border-zinc-800 px-3 py-2 text-xs text-zinc-200"
              />
            </div>

            <div className="space-y-1">
              <label className="block text-xs text-zinc-400">
                Cookie tùy chọn (nếu domain bật xác thực trình duyệt Cloudflare):
              </label>
              <input
                type="text"
                value={settings.custom_cookie}
                onChange={(e) =>
                  setSettings({ ...settings, custom_cookie: e.target.value })
                }
                placeholder="Ví dụ: cf_clearance=..."
                className="w-full rounded-xl bg-zinc-950 border border-zinc-800 px-3 py-2 text-xs text-zinc-200"
              />
            </div>

            <div className="space-y-1">
              <label className="block text-xs text-zinc-400">
                User-Agent tùy chọn (khớp với trình duyệt lấy Cookie):
              </label>
              <input
                type="text"
                value={settings.custom_user_agent}
                onChange={(e) =>
                  setSettings({ ...settings, custom_user_agent: e.target.value })
                }
                placeholder="Để trống để dùng Chrome Android mặc định"
                className="w-full rounded-xl bg-zinc-950 border border-zinc-800 px-3 py-2 text-xs text-zinc-200"
              />
            </div>
          </div>
        )}
      </section>

      <div className="flex items-center justify-between gap-3">
        {saveMessage ? (
          <span className="text-xs font-medium text-emerald-400">
            {saveMessage}
          </span>
        ) : (
          <span />
        )}

        <button
          type="submit"
          disabled={saving}
          className="inline-flex items-center gap-2 rounded-xl bg-violet-600 hover:bg-violet-500 disabled:opacity-50 px-6 py-2.5 text-xs sm:text-sm font-semibold text-white shadow-lg"
        >
          <Save className="w-4 h-4" />
          {saving ? "Đang lưu..." : "Lưu cài đặt"}
        </button>
      </div>
    </form>
  );
};

import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import "./App.css";

interface DbStatus {
  db_path: string;
  frame_count: number;
}

interface ActiveWindowInfo {
  pid: number;
  process_name: string;
  process_path: string;
  window_title: string;
}

interface FrameRecord {
  id: number;
  timestamp: number;
  process_name: string;
  window_title: string;
  extracted_text: string;
  source_hint: string | null;
}

function App() {
  const [status, setStatus] = useState<DbStatus | null>(null);
  const [activeWin, setActiveWin] = useState<ActiveWindowInfo | null>(null);
  const [query, setQuery] = useState("");
  const [frames, setFrames] = useState<FrameRecord[]>([]);
  const [error, setError] = useState<string | null>(null);

  async function refreshStatus() {
    try {
      const dbStatus = await invoke<DbStatus>("get_db_status");
      setStatus(dbStatus);
      const recent = await invoke<FrameRecord[]>("list_recent_frames", { limit: 20 });
      setFrames(recent);
      setError(null);
    } catch (err) {
      setError(String(err));
    }
  }

  async function handleSearch(e: React.FormEvent) {
    e.preventDefault();
    try {
      const results = await invoke<FrameRecord[]>("search_frames", {
        query,
        limit: 50,
      });
      setFrames(results);
      setError(null);
    } catch (err) {
      setError(String(err));
    }
  }

  async function inspectActiveWindow() {
    try {
      const info = await invoke<ActiveWindowInfo>("get_active_window");
      setActiveWin(info);
      setError(null);
    } catch (err) {
      setError(String(err));
    }
  }

  useEffect(() => {
    refreshStatus();
  }, []);

  return (
    <main className="min-h-screen bg-zinc-950 text-zinc-100 p-6">
      <div className="max-w-4xl mx-auto space-y-6">
        <header className="flex items-center justify-between border-b border-zinc-800 pb-4">
          <div>
            <h1 className="text-xl font-semibold tracking-tight text-white">
              LocalRecall
            </h1>
            <p className="text-xs text-zinc-400">
              %100 Yerel &amp; Çevrimdışı Windows 11 Hafızası
            </p>
          </div>
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={inspectActiveWindow}
              className="px-3 py-1.5 text-xs font-medium rounded-md bg-zinc-800 hover:bg-zinc-700 text-zinc-200 transition cursor-pointer"
            >
              Aktif Pencereyi Oku
            </button>
            <button
              type="button"
              onClick={refreshStatus}
              className="px-3 py-1.5 text-xs font-medium rounded-md bg-emerald-600/20 hover:bg-emerald-600/30 text-emerald-300 border border-emerald-500/30 transition cursor-pointer"
            >
              Yenile
            </button>
          </div>
        </header>

        {error && (
          <div className="rounded-lg border border-red-500/30 bg-red-950/40 px-4 py-2.5 text-xs text-red-300">
            {error}
          </div>
        )}

        <section className="grid grid-cols-1 md:grid-cols-2 gap-4">
          <div className="rounded-lg border border-zinc-800 bg-zinc-900/60 p-4 space-y-1">
            <div className="text-xs uppercase tracking-wider text-zinc-500">
              Yerel Veritabanı (WAL + FTS5 + vec0)
            </div>
            <div className="text-sm font-mono text-zinc-300 truncate" title={status?.db_path}>
              {status ? status.db_path : "Yükleniyor..."}
            </div>
            <div className="text-xs text-zinc-400">
              Kayıtlı kare: <span className="text-zinc-100 font-medium">{status?.frame_count ?? 0}</span>
            </div>
          </div>

          <div className="rounded-lg border border-zinc-800 bg-zinc-900/60 p-4 space-y-1">
            <div className="text-xs uppercase tracking-wider text-zinc-500">
              Son Okunan Aktif Pencere
            </div>
            {activeWin ? (
              <>
                <div className="text-sm font-medium text-zinc-200 truncate">
                  {activeWin.process_name}{" "}
                  <span className="text-xs font-mono text-zinc-500">
                    (PID {activeWin.pid})
                  </span>
                </div>
                <div className="text-xs text-zinc-400 truncate" title={activeWin.window_title}>
                  {activeWin.window_title || "(Başlıksız pencere)"}
                </div>
              </>
            ) : (
              <div className="text-xs text-zinc-500">
                Test etmek için &ldquo;Aktif Pencereyi Oku&rdquo; butonuna tıklayın.
              </div>
            )}
          </div>
        </section>

        <form onSubmit={handleSearch} className="flex gap-2">
          <input
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Hafızada FTS5 ile ara (pencere başlığı, uygulama, metin)..."
            className="flex-1 rounded-lg border border-zinc-800 bg-zinc-900 px-3.5 py-2 text-sm text-zinc-100 placeholder:text-zinc-500 focus:outline-none focus:border-zinc-600"
          />
          <button
            type="submit"
            className="px-4 py-2 rounded-lg bg-zinc-100 text-zinc-950 text-sm font-medium hover:bg-white transition cursor-pointer"
          >
            Ara
          </button>
        </form>

        <section className="space-y-2">
          <h2 className="text-xs uppercase tracking-wider text-zinc-500">
            Kayıtlar ({frames.length})
          </h2>
          {frames.length === 0 ? (
            <div className="rounded-lg border border-dashed border-zinc-800 p-8 text-center text-sm text-zinc-500">
              Henüz kayıtlı ekran hafızası bulunmuyor.
            </div>
          ) : (
            <div className="space-y-2">
              {frames.map((frame) => (
                <article
                  key={frame.id}
                  className="rounded-lg border border-zinc-800 bg-zinc-900/40 p-3.5 space-y-1"
                >
                  <div className="flex items-center justify-between text-xs text-zinc-400">
                    <span className="font-mono text-emerald-400">{frame.process_name}</span>
                    <span>{new Date(frame.timestamp * 1000).toLocaleString("tr-TR")}</span>
                  </div>
                  <div className="text-sm font-medium text-zinc-200">{frame.window_title}</div>
                  {frame.extracted_text && (
                    <p className="text-xs text-zinc-400 line-clamp-2">{frame.extracted_text}</p>
                  )}
                </article>
              ))}
            </div>
          )}
        </section>
      </div>
    </main>
  );
}

export default App;

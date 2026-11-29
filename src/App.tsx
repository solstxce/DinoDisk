import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Button } from "@/components/ui/button";
import { Skeleton } from "@/components/ui/skeleton";
import { ScrollArea } from "@/components/ui/scroll-area";
import { RefreshCw, HardDrive, Download } from "lucide-react";
import { DiskCard } from "@/components/DiskCard";
import { ThemeSwitcher } from "@/components/ThemeSwitcher";
import { mergeHdsHistory, recordTemps, tempSeries, type TempSample } from "@/lib/history";
import { DiskDetail } from "@/components/DiskDetail";
import type { DiskInfo } from "@/types";
import { cn } from "@/lib/utils";

const REFRESH_MS = 60_000;

export default function App() {
  const [disks, setDisks] = useState<DiskInfo[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [selected, setSelected] = useState<number>(0);
  const [autoRefresh, setAutoRefresh] = useState(true);
  const [version, setVersion] = useState<string | null>(null);
  const [history, setHistory] = useState<Record<string, TempSample[]>>({});
  const [importNote, setImportNote] = useState<string | null>(null);
  const [importing, setImporting] = useState(false);
  const timer = useRef<ReturnType<typeof setInterval> | null>(null);

  const importHds = useCallback(async () => {
    setImporting(true);
    setImportNote(null);
    try {
      const result = await invoke<
        Array<{
          serial: string;
          model: string;
          dayMs: number;
          maxTemp: number | null;
          avgTemp: number | null;
          health: number | null;
          powerOnSeconds: number | null;
        }>
      >("import_hds_history");
      setHistory((h) => {
        const { history: merged, imported } = mergeHdsHistory(h, result);
        setImportNote(imported > 0 ? `Imported ${imported} days` : "No new history found");
        return merged;
      });
    } catch (e) {
      setImportNote(String(e));
    } finally {
      setImporting(false);
    }
  }, []);

  const scan = useCallback(async () => {
    setError(null);
    try {
      const result = await invoke<DiskInfo[]>("scan_disks");
      setDisks(result);
      setHistory(recordTemps(result));
      setSelected((s) => Math.min(s, Math.max(0, result.length - 1)));
    } catch (e) {
      setError(String(e));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    scan();
    invoke<string>("smartctl_version")
      .then(setVersion)
      .catch(() => setVersion(null));

    const unlistenSelect = listen<number>("select-drive", (event) => {
      if (typeof event.payload === "number") {
        setSelected(event.payload);
      }
    });
    const unlistenRefresh = listen("tray-refresh", () => {
      scan();
    });

    return () => {
      unlistenSelect.then((fn) => fn());
      unlistenRefresh.then((fn) => fn());
    };
  }, [scan]);

  useEffect(() => {
    if (timer.current) clearInterval(timer.current);
    if (!autoRefresh) return;

    const start = () => {
      if (timer.current) clearInterval(timer.current);
      if (!document.hidden) {
        timer.current = setInterval(scan, REFRESH_MS);
      }
    };

    const onVisibility = () => {
      if (document.hidden) {
        if (timer.current) {
          clearInterval(timer.current);
          timer.current = null;
        }
      } else {
        scan();
        start();
      }
    };

    start();
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      document.removeEventListener("visibilitychange", onVisibility);
      if (timer.current) clearInterval(timer.current);
    };
  }, [autoRefresh, scan]);

  const healthCounts = useMemo(() => {
    let good = 0;
    let warn = 0;
    let crit = 0;
    for (const d of disks) {
      if (d.status === "good") good++;
      else if (d.status === "warning") warn++;
      else if (d.status === "critical") crit++;
    }
    return { good, warn, crit };
  }, [disks]);

  const hasSelection = disks.length > 0 && selected < disks.length;

  return (
    <div className="flex h-screen w-screen flex-col overflow-hidden bg-background text-foreground">
      {/* Top Header */}
      <header className="flex h-14 shrink-0 items-center justify-between border-b border-border/80 bg-card/30 px-5">
        <div className="flex items-center gap-3">
          <img
            src="/app-icon.png"
            alt="DinoDisk"
            className="h-8 w-8 rounded-lg shadow-xs"
          />
          <div>
            <h1 className="text-sm font-semibold leading-tight tracking-tight">DinoDisk</h1>
            <p className="text-[11px] leading-tight text-muted-foreground">
              Drive health &amp; thermal monitor
            </p>
          </div>
        </div>

        <div className="flex items-center gap-2.5">
          <ThemeSwitcher />

          <label className="flex cursor-pointer select-none items-center gap-2 rounded-lg border border-border/70 bg-muted/30 px-2.5 py-1.5 text-xs text-muted-foreground transition-colors hover:text-foreground">
            <input
              type="checkbox"
              checked={autoRefresh}
              onChange={(e) => setAutoRefresh(e.target.checked)}
              className="h-3.5 w-3.5 rounded accent-emerald-400"
            />
            Auto-refresh
          </label>

          <div className="flex items-center gap-2">
            {importNote && (
              <span className="max-w-[200px] truncate rounded-md bg-muted/50 px-2 py-1 text-xs text-muted-foreground" title={importNote}>
                {importNote}
              </span>
            )}
            <Button size="sm" variant="outline" onClick={importHds} disabled={importing}>
              <Download className={cn("h-3.5 w-3.5", importing && "animate-pulse")} />
              Import HDS
            </Button>
            <Button size="sm" variant="outline" onClick={() => scan()} disabled={loading}>
              <RefreshCw className={cn("h-3.5 w-3.5", loading && "animate-spin")} />
              Refresh
            </Button>
          </div>
        </div>
      </header>

      {/* Main Split View */}
      <div className="flex min-h-0 flex-1 overflow-hidden">
        {/* Sidebar */}
        <aside className="flex h-full w-[320px] shrink-0 flex-col overflow-hidden border-r border-border/80 bg-sidebar/40">
          {/* Sidebar Header */}
          <div className="flex h-10 shrink-0 items-center justify-between border-b border-border/60 px-4">
            <div className="flex items-center gap-2">
              <span className="text-[11px] font-semibold uppercase tracking-wider text-muted-foreground">
                Drives
              </span>
              <span className="rounded-md bg-muted/70 px-1.5 py-0.5 text-[10px] font-semibold tabular-nums text-foreground/80">
                {disks.length}
              </span>
            </div>

            {disks.length > 0 && (
              <div className="flex items-center gap-2 text-[11px] tabular-nums">
                {healthCounts.good > 0 && (
                  <span className="inline-flex items-center gap-1 text-emerald-400">
                    <span className="h-1.5 w-1.5 rounded-full bg-emerald-400" />
                    {healthCounts.good}
                  </span>
                )}
                {healthCounts.warn > 0 && (
                  <span className="inline-flex items-center gap-1 text-amber-400">
                    <span className="h-1.5 w-1.5 rounded-full bg-amber-400" />
                    {healthCounts.warn}
                  </span>
                )}
                {healthCounts.crit > 0 && (
                  <span className="inline-flex items-center gap-1 text-red-400">
                    <span className="h-1.5 w-1.5 rounded-full bg-red-400" />
                    {healthCounts.crit}
                  </span>
                )}
              </div>
            )}
          </div>

          {/* Sidebar List */}
          <ScrollArea className="min-h-0 flex-1">
            <div className="flex w-full flex-col gap-2.5 p-3">
              {loading && disks.length === 0 && (
                <>
                  <Skeleton className="h-[132px] w-full rounded-xl" />
                  <Skeleton className="h-[132px] w-full rounded-xl" />
                  <Skeleton className="h-[132px] w-full rounded-xl" />
                </>
              )}

              {disks.map((disk, i) => (
                <DiskCard
                  key={disk.device}
                  disk={disk}
                  index={i}
                  selected={selected === i}
                  onSelect={setSelected}
                  samples={tempSeries(history, disk)}
                />
              ))}

              {!loading && disks.length === 0 && !error && (
                <div className="rounded-xl border border-dashed border-border/80 p-6 text-center text-xs text-muted-foreground">
                  No drives detected
                </div>
              )}

              {error && (
                <div className="rounded-xl border border-red-500/30 bg-red-500/10 p-3 text-xs leading-relaxed text-red-400">
                  {error}
                </div>
              )}
            </div>
          </ScrollArea>
        </aside>

        {/* Detail Pane */}
        <main className="min-w-0 flex-1 overflow-y-auto p-6">
          {hasSelection ? (
            <DiskDetail
              disk={disks[selected]}
              samples={tempSeries(history, disks[selected])}
            />
          ) : (
            !loading && (
              <div className="flex h-full flex-col items-center justify-center gap-2 text-center">
                <div className="flex h-12 w-12 items-center justify-center rounded-2xl border border-border/70 bg-card text-muted-foreground">
                  <HardDrive className="h-6 w-6" />
                </div>
                <p className="text-sm font-medium text-foreground/80">
                  {error ? "smartctl unavailable" : "No drives detected"}
                </p>
                <p className="max-w-sm text-xs text-muted-foreground">
                  {error
                    ? "Install smartmontools or set the DINODISK_SMARTCTL environment variable."
                    : "Click Refresh to scan connected storage devices."}
                </p>
              </div>
            )
          )}
        </main>
      </div>

      {/* Footer */}
      <footer className="flex h-8 shrink-0 items-center justify-between border-t border-border/80 bg-card/20 px-5 text-[11px] text-muted-foreground">
        <span className="tabular-nums">
          {disks.length} drive{disks.length === 1 ? "" : "s"} · data via smartctl
          {version ? ` (${version})` : ""}
        </span>
        <span>Attribute detail and self-test logs may require running as administrator</span>
      </footer>
    </div>
  );
}

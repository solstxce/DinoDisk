import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Button } from "@/components/ui/button";
import { Skeleton } from "@/components/ui/skeleton";
import { ScrollArea } from "@/components/ui/scroll-area";
import {
  RefreshCw,
  HardDrive,
  Settings,
  Maximize2,
  Minimize2,
  PanelLeftClose,
  PanelLeftOpen,
  ArrowUpCircle,
  Activity,
  PieChart,
  Download,
  X,
} from "lucide-react";
import { DiskCard } from "@/components/DiskCard";
import { SpaceAnalyzer } from "@/components/SpaceAnalyzer";
import { ThemeSwitcher } from "@/components/ThemeSwitcher";
import {
  SettingsDrawer,
  type UpdateInfo,
  type UpdateProgress,
} from "@/components/SettingsDrawer";
import { mergeHdsHistory, recordTemps, tempSeries, type TempSample } from "@/lib/history";
import {
  loadLayoutState,
  presetTiles,
  saveLayoutState,
  type LayoutPresetId,
  type LayoutState,
  type TileConfig,
} from "@/lib/layout";
import { DiskDetail } from "@/components/DiskDetail";
import type { DiskInfo } from "@/types";
import { cn } from "@/lib/utils";

const REFRESH_MS = 15_000;
const HDS_PROMPT_KEY = "dinodisk.hds.prompted";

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
  const [showHdsPrompt, setShowHdsPrompt] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [appMode, setAppMode] = useState<"health" | "space">("health");
  const [isFullscreen, setIsFullscreen] = useState(false);
  const [layout, setLayout] = useState<LayoutState>(loadLayoutState);
  const [resizingSidebar, setResizingSidebar] = useState(false);
  const [updateInfo, setUpdateInfo] = useState<UpdateInfo | null>(null);
  const [updateChecking, setUpdateChecking] = useState(false);
  const [updateDownloading, setUpdateDownloading] = useState(false);
  const [updateProgress, setUpdateProgress] = useState<UpdateProgress | null>(null);
  const [updateError, setUpdateError] = useState<string | null>(null);
  const timer = useRef<ReturnType<typeof setInterval> | null>(null);

  const checkForUpdate = useCallback(async (silent = false) => {
    setUpdateChecking(true);
    if (!silent) setUpdateError(null);
    try {
      const info = await invoke<UpdateInfo>("check_for_update");
      setUpdateInfo(info);
    } catch (e) {
      if (!silent) setUpdateError(String(e));
    } finally {
      setUpdateChecking(false);
    }
  }, []);

  const installUpdate = useCallback(async () => {
    if (!updateInfo?.assetUrl || !updateInfo?.assetName) return;
    setUpdateDownloading(true);
    setUpdateError(null);
    setUpdateProgress({
      downloaded: 0,
      total: updateInfo.assetSize ?? 0,
      percent: 0,
      speedBps: 0,
      threads: 6,
      stage: "downloading",
      filePath: null,
    });
    try {
      await invoke<string>("download_and_install_update", {
        assetUrl: updateInfo.assetUrl,
        assetName: updateInfo.assetName,
        assetSize: updateInfo.assetSize,
      });
    } catch (e) {
      setUpdateError(String(e));
    } finally {
      setUpdateDownloading(false);
    }
  }, [updateInfo]);

  useEffect(() => {
    saveLayoutState(layout);
  }, [layout]);

  const toggleFullscreen = useCallback(async () => {
    try {
      const win = getCurrentWindow();
      const current = await win.isFullscreen();
      await win.setFullscreen(!current);
      setIsFullscreen(!current);
    } catch {
      // Fallback for non-Tauri browser preview
      if (!document.fullscreenElement) {
        await document.documentElement.requestFullscreen?.();
        setIsFullscreen(true);
      } else {
        await document.exitFullscreen?.();
        setIsFullscreen(false);
      }
    }
  }, []);

  // Support F11 shortcut for fullscreen
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "F11") {
        e.preventDefault();
        toggleFullscreen();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [toggleFullscreen]);

  // Sidebar drag-to-resize
  useEffect(() => {
    if (!resizingSidebar) return;
    const onMove = (e: MouseEvent) => {
      const nextWidth = Math.max(240, Math.min(480, e.clientX));
      setLayout((prev) => ({ ...prev, sidebarWidth: nextWidth }));
    };
    const onUp = () => setResizingSidebar(false);
    document.body.style.cursor = "col-resize";
    document.body.style.userSelect = "none";
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
    return () => {
      document.body.style.cursor = "";
      document.body.style.userSelect = "";
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
  }, [resizingSidebar]);

  const handleSelectPreset = useCallback((presetId: LayoutPresetId) => {
    setLayout((prev) => ({
      ...prev,
      presetId,
      tiles: presetTiles(presetId),
    }));
  }, []);

  const handleTilesChange = useCallback((tiles: TileConfig[]) => {
    setLayout((prev) => ({ ...prev, tiles }));
  }, []);

  const handleResetLayout = useCallback(() => {
    setLayout((prev) => ({
      ...prev,
      sidebarWidth: 320,
      sidebarCollapsed: false,
      tiles: presetTiles(prev.presetId),
    }));
  }, []);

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
      try {
        localStorage.setItem(HDS_PROMPT_KEY, "imported");
      } catch {
        // ignore
      }
      setShowHdsPrompt(false);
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
    const unlistenDisks = listen<DiskInfo[]>("disks-updated", (event) => {
      if (Array.isArray(event.payload) && event.payload.length > 0) {
        setDisks(event.payload);
        setHistory(recordTemps(event.payload));
        setSelected((s) => Math.min(s, Math.max(0, event.payload.length - 1)));
      }
    });
    const unlistenUpdate = listen<UpdateProgress>("update-progress", (event) => {
      setUpdateProgress(event.payload);
    });

    // Silent background update check on startup
    checkForUpdate(true);

    // Auto-detect existing Hard Disk Sentinel database and prompt user once
    let alreadyPrompted = false;
    try {
      alreadyPrompted = Boolean(localStorage.getItem(HDS_PROMPT_KEY));
    } catch {
      alreadyPrompted = true;
    }
    if (!alreadyPrompted) {
      invoke<boolean>("has_hds_database")
        .then((exists) => {
          if (exists) setShowHdsPrompt(true);
        })
        .catch(() => {});
    }

    return () => {
      unlistenSelect.then((fn) => fn());
      unlistenRefresh.then((fn) => fn());
      unlistenDisks.then((fn) => fn());
      unlistenUpdate.then((fn) => fn());
    };
  }, [scan, checkForUpdate]);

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
      <header className="flex h-14 shrink-0 items-center justify-between border-b border-border/80 bg-card/30 px-4">
        <div className="flex items-center gap-2.5">
          <Button
            size="sm"
            variant="ghost"
            onClick={() =>
              setLayout((prev) => ({
                ...prev,
                sidebarCollapsed: !prev.sidebarCollapsed,
              }))
            }
            className="h-8 w-8 p-0 text-muted-foreground hover:text-foreground"
            title={layout.sidebarCollapsed ? "Show drives sidebar" : "Hide drives sidebar"}
          >
            {layout.sidebarCollapsed ? (
              <PanelLeftOpen className="h-4 w-4" />
            ) : (
              <PanelLeftClose className="h-4 w-4" />
            )}
          </Button>
          <img
            src="/app-icon.png"
            alt="DinoDisk"
            className="h-8 w-8 rounded-lg shadow-xs"
          />
          <div>
            <h1 className="text-sm font-semibold leading-tight tracking-tight">DinoDisk</h1>
            <p className="text-[11px] leading-tight text-muted-foreground">
              Drive health &amp; space analyzer
            </p>
          </div>

          <div className="ml-2 inline-flex items-center rounded-lg border border-border/70 bg-muted/40 p-0.5">
            <button
              type="button"
              onClick={() => setAppMode("health")}
              className={cn(
                "inline-flex items-center gap-1.5 rounded-md px-2.5 py-1 text-xs font-medium transition-colors",
                appMode === "health"
                  ? "bg-background text-foreground shadow-xs"
                  : "text-muted-foreground hover:text-foreground",
              )}
            >
              <Activity className="h-3.5 w-3.5" />
              Health
            </button>
            <button
              type="button"
              onClick={() => setAppMode("space")}
              className={cn(
                "inline-flex items-center gap-1.5 rounded-md px-2.5 py-1 text-xs font-medium transition-colors",
                appMode === "space"
                  ? "bg-background text-foreground shadow-xs"
                  : "text-muted-foreground hover:text-foreground",
              )}
            >
              <PieChart className="h-3.5 w-3.5" />
              Space
            </button>
          </div>
        </div>

        <div className="flex items-center gap-2">
          {updateInfo?.updateAvailable && (
            <Button
              size="sm"
              variant="outline"
              onClick={() => setSettingsOpen(true)}
              className="gap-1.5 border-emerald-500/40 bg-emerald-500/10 text-xs text-emerald-400 hover:bg-emerald-500/20 hover:text-emerald-300"
            >
              <ArrowUpCircle className="h-3.5 w-3.5" />
              <span className="hidden md:inline">Update v{updateInfo.latestVersion}</span>
            </Button>
          )}

          <ThemeSwitcher />

          <Button size="sm" variant="outline" onClick={() => scan()} disabled={loading}>
            <RefreshCw className={cn("h-3.5 w-3.5", loading && "animate-spin")} />
            <span className="hidden sm:inline">Refresh</span>
          </Button>

          <Button
            size="sm"
            variant="outline"
            onClick={toggleFullscreen}
            className="w-8 px-0"
            title={isFullscreen ? "Exit fullscreen (F11)" : "Enter fullscreen (F11)"}
          >
            {isFullscreen ? (
              <Minimize2 className="h-3.5 w-3.5" />
            ) : (
              <Maximize2 className="h-3.5 w-3.5" />
            )}
          </Button>

          <Button
            size="sm"
            variant="outline"
            onClick={() => setSettingsOpen(true)}
            className="w-8 px-0"
            title="Settings & HDS Import"
          >
            <Settings className="h-3.5 w-3.5" />
          </Button>
        </div>
      </header>

      {/* One-time Auto-Import Hard Disk Sentinel Prompt */}
      {showHdsPrompt && (
        <div className="flex shrink-0 flex-wrap items-center justify-between gap-3 border-b border-primary/30 bg-primary/10 px-5 py-2 text-xs">
          <div className="flex items-center gap-2 text-foreground">
            <Download className="h-3.5 w-3.5 shrink-0 text-primary" />
            <span>
              <strong>Hard Disk Sentinel</strong> history detected on this PC. Would you like to import your historical drive temperatures?
            </span>
          </div>
          <div className="flex items-center gap-2">
            <Button
              size="sm"
              onClick={importHds}
              disabled={importing}
              className="h-7 px-2.5 text-xs"
            >
              {importing ? "Importing…" : "Import Now"}
            </Button>
            <Button
              size="sm"
              variant="ghost"
              onClick={() => {
                try {
                  localStorage.setItem(HDS_PROMPT_KEY, "dismissed");
                } catch {
                  // ignore
                }
                setShowHdsPrompt(false);
              }}
              className="h-7 px-2 text-xs text-muted-foreground hover:text-foreground"
            >
              <X className="h-3.5 w-3.5" />
              Not Now
            </Button>
          </div>
        </div>
      )}

      {/* Main Workspace */}
      {appMode === "space" ? (
        <div className="flex min-h-0 flex-1 overflow-hidden">
          <SpaceAnalyzer />
        </div>
      ) : (
      <div className="flex min-h-0 flex-1 overflow-hidden">
        {/* Resizable Sidebar */}
        {!layout.sidebarCollapsed && (
          <>
            <aside
              style={{ width: layout.sidebarWidth }}
              className="flex h-full shrink-0 flex-col overflow-hidden border-r border-border/80 bg-sidebar/40"
            >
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

            {/* Draggable Splitter Handle */}
            <div
              role="separator"
              aria-orientation="vertical"
              onMouseDown={() => setResizingSidebar(true)}
              onDoubleClick={() =>
                setLayout((prev) => ({ ...prev, sidebarWidth: 320 }))
              }
              title="Drag to resize sidebar (double-click to reset)"
              className={cn(
                "w-1 shrink-0 cursor-col-resize bg-transparent transition-colors hover:bg-primary/40",
                resizingSidebar && "bg-primary/60",
              )}
            />
          </>
        )}

        {/* Detail Pane — Full-bleed responsive canvas */}
        <main className="min-w-0 flex-1 overflow-y-auto p-5 lg:p-6">
          {hasSelection ? (
            <DiskDetail
              disk={disks[selected]}
              samples={tempSeries(history, disks[selected])}
              presetId={layout.presetId}
              tiles={layout.tiles}
              onSelectPreset={handleSelectPreset}
              onTilesChange={handleTilesChange}
              onResetLayout={handleResetLayout}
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
      )}

      {/* Footer */}
      <footer className="flex h-8 shrink-0 items-center justify-between border-t border-border/80 bg-card/20 px-5 text-[11px] text-muted-foreground">
        <span className="tabular-nums">
          {disks.length} drive{disks.length === 1 ? "" : "s"} · data via smartctl
          {version ? ` (${version})` : ""}
        </span>
        <span>
          Press F11 for fullscreen · Attribute detail &amp; self-tests may require admin
        </span>
      </footer>

      {/* Settings Drawer */}
      <SettingsDrawer
        open={settingsOpen}
        onClose={() => setSettingsOpen(false)}
        autoRefresh={autoRefresh}
        onAutoRefreshChange={setAutoRefresh}
        importing={importing}
        importNote={importNote}
        onImportHds={importHds}
        layout={layout}
        onSelectPreset={handleSelectPreset}
        onResetLayout={handleResetLayout}
        version={version}
        updateInfo={updateInfo}
        updateChecking={updateChecking}
        updateDownloading={updateDownloading}
        updateProgress={updateProgress}
        updateError={updateError}
        onCheckUpdate={() => checkForUpdate(false)}
        onInstallUpdate={installUpdate}
      />
    </div>
  );
}

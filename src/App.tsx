import { Suspense, lazy, useCallback, useEffect, useMemo, useRef, useState } from "react";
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
import { ThemeSwitcher } from "@/components/ThemeSwitcher";
import {
  SettingsDrawer,
  type UpdateInfo,
  type UpdateProgress,
} from "@/components/SettingsDrawer";
import {
  loadCachedDisks,
  loadHistory,
  mergeHdsHistory,
  recordTemps,
  saveCachedDisks,
  tempSeries,
  type TempSample,
} from "@/lib/history";

const SpaceAnalyzer = lazy(() =>
  import("@/components/SpaceAnalyzer").then((m) => ({ default: m.SpaceAnalyzer })),
);
import {
  loadLayoutState,
  presetTiles,
  saveLayoutState,
  type LayoutPresetId,
  type LayoutState,
  type TileConfig,
} from "@/lib/layout";
import { DiskDetail } from "@/components/DiskDetail";
import { applyTheme, loadSavedTheme, type ThemeMode } from "@/lib/themes";
import type { DiskInfo } from "@/types";
import { cn } from "@/lib/utils";

const REFRESH_MS = 10_000;
const HDS_PROMPT_KEY = "dinodisk.hds.prompted";

export default function App() {
  const [disks, setDisks] = useState<DiskInfo[]>(() => loadCachedDisks());
  const [loading, setLoading] = useState(() => loadCachedDisks().length === 0);
  const [error, setError] = useState<string | null>(null);
  const [selected, setSelected] = useState<number>(0);
  const [autoRefresh, setAutoRefresh] = useState(true);
  const [version, setVersion] = useState<string | null>(null);
  const [history, setHistory] = useState<Record<string, TempSample[]>>(() => loadHistory());
  const [importNote, setImportNote] = useState<string | null>(null);
  const [importing, setImporting] = useState(false);
  const [showHdsPrompt, setShowHdsPrompt] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [appMode, setAppMode] = useState<"health" | "space">("health");
  const [themePresetId, setThemePresetId] = useState<string>(() => loadSavedTheme().presetId);
  const [themeMode, setThemeMode] = useState<ThemeMode>(() => loadSavedTheme().mode);
  const [isFullscreen, setIsFullscreen] = useState(false);
  const [layout, setLayout] = useState<LayoutState>(() => {
    const saved = loadLayoutState();
    if (typeof window !== "undefined" && window.innerWidth < 768) {
      return { ...saved, sidebarCollapsed: true };
    }
    return saved;
  });
  const [exitToast, setExitToast] = useState(false);
  const lastBackRef = useRef(0);
  const exitToastTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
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
    applyTheme(themePresetId, themeMode);
  }, [themePresetId, themeMode]);

  useEffect(() => {
    saveLayoutState(layout);
  }, [layout]);

  useEffect(() => {
    const win = window as Window & { __dinodiskHandleBack?: () => "handled" | "exit" };
    win.__dinodiskHandleBack = () => {
      // 1. Close open popovers (e.g., ThemeSwitcher)
      const popEvt = new CustomEvent("dinodisk-back-popover", { cancelable: true });
      window.dispatchEvent(popEvt);
      if (popEvt.defaultPrevented) return "handled";

      // 2. Close Settings drawer
      if (settingsOpen) {
        setSettingsOpen(false);
        return "handled";
      }

      // 3. Return from Space Analyzer to Health view
      if (appMode === "space") {
        setAppMode("health");
        return "handled";
      }

      // 4. Close mobile drives drawer
      if (window.innerWidth < 768 && !layout.sidebarCollapsed) {
        setLayout((prev) => ({ ...prev, sidebarCollapsed: true }));
        return "handled";
      }

      // 4. Return from sub-tabs (Temperature/Attributes/NVMe/Self-tests) to Overview
      const tabEvt = new CustomEvent("dinodisk-back", { cancelable: true });
      window.dispatchEvent(tabEvt);
      if (tabEvt.defaultPrevented) return "handled";

      // 5. Double-back to exit protection
      const now = Date.now();
      if (now - lastBackRef.current < 2000) {
        setExitToast(false);
        return "exit";
      }
      lastBackRef.current = now;
      setExitToast(true);
      if (exitToastTimer.current) clearTimeout(exitToastTimer.current);
      exitToastTimer.current = setTimeout(() => setExitToast(false), 2000);
      return "handled";
    };
    return () => {
      delete win.__dinodiskHandleBack;
    };
  }, [settingsOpen, appMode, layout.sidebarCollapsed]);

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
      saveCachedDisks(result);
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

    const onUsbChanged = () => {
      scan();
    };
    window.addEventListener("dinodisk-usb-changed", onUsbChanged);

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
      window.removeEventListener("dinodisk-usb-changed", onUsbChanged);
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
    <div className="flex h-dvh w-screen flex-col overflow-hidden bg-background text-foreground pt-[env(safe-area-inset-top)] pb-[env(safe-area-inset-bottom)]">
      {/* Top Header */}
      <header className="flex h-14 shrink-0 items-center justify-between gap-2 border-b border-border/80 bg-card/30 px-2.5 sm:px-4">
        <div className="flex min-w-0 items-center gap-2 sm:gap-2.5">
          <Button
            size="sm"
            variant="ghost"
            onClick={() =>
              setLayout((prev) => ({
                ...prev,
                sidebarCollapsed: !prev.sidebarCollapsed,
              }))
            }
            className="h-8 w-8 shrink-0 p-0 text-muted-foreground hover:text-foreground"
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
            className="h-7 w-7 shrink-0 rounded-lg shadow-xs sm:h-8 sm:w-8"
          />
          <div className="min-w-0">
            <h1 className="truncate text-sm font-semibold leading-tight tracking-tight">DinoDisk</h1>
            <p className="hidden truncate text-[11px] leading-tight text-muted-foreground sm:block">
              Drive health &amp; space analyzer
            </p>
          </div>

          <div className="ml-1 inline-flex shrink-0 items-center rounded-lg border border-border/70 bg-muted/40 p-0.5 sm:ml-2">
            <button
              type="button"
              onClick={() => setAppMode("health")}
              className={cn(
                "inline-flex items-center gap-1.5 rounded-md px-2 py-1 text-xs font-medium transition-colors sm:px-2.5",
                appMode === "health"
                  ? "bg-background text-foreground shadow-xs"
                  : "text-muted-foreground hover:text-foreground",
              )}
              title="Drive Health"
            >
              <Activity className="h-3.5 w-3.5" />
              <span className="hidden sm:inline">Health</span>
            </button>
            <button
              type="button"
              onClick={() => setAppMode("space")}
              className={cn(
                "inline-flex items-center gap-1.5 rounded-md px-2 py-1 text-xs font-medium transition-colors sm:px-2.5",
                appMode === "space"
                  ? "bg-background text-foreground shadow-xs"
                  : "text-muted-foreground hover:text-foreground",
              )}
              title="Space Analyzer"
            >
              <PieChart className="h-3.5 w-3.5" />
              <span className="hidden sm:inline">Space</span>
            </button>
          </div>
        </div>

        <div className="flex shrink-0 items-center gap-1.5 sm:gap-2">
          {updateInfo?.updateAvailable && (
            <Button
              size="sm"
              variant="outline"
              onClick={() => setSettingsOpen(true)}
              className="hidden gap-1.5 border-emerald-500/40 bg-emerald-500/10 px-2.5 text-xs text-emerald-400 hover:bg-emerald-500/20 hover:text-emerald-300 md:inline-flex"
            >
              <ArrowUpCircle className="h-3.5 w-3.5" />
              <span>Update v{updateInfo.latestVersion}</span>
            </Button>
          )}

          <div className="hidden md:flex">
            <ThemeSwitcher
              presetId={themePresetId}
              mode={themeMode}
              onPresetChange={setThemePresetId}
              onModeChange={setThemeMode}
            />
          </div>

          <Button size="sm" variant="outline" onClick={() => scan()} disabled={loading} className="px-2 sm:px-2.5">
            <RefreshCw className={cn("h-3.5 w-3.5", loading && "animate-spin")} />
            <span className="hidden sm:inline">Refresh</span>
          </Button>

          <Button
            size="sm"
            variant="outline"
            onClick={toggleFullscreen}
            className="hidden w-8 px-0 md:inline-flex"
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
          <Suspense
            fallback={
              <div className="flex h-full w-full items-center justify-center text-xs text-muted-foreground">
                Loading Space Analyzer…
              </div>
            }
          >
            <SpaceAnalyzer />
          </Suspense>
        </div>
      ) : (
      <div className="relative flex min-h-0 flex-1 overflow-hidden">
        {/* Resizable Sidebar */}
        {!layout.sidebarCollapsed && (
          <>
            <div
              onClick={() =>
                setLayout((prev) => ({ ...prev, sidebarCollapsed: true }))
              }
              className="fixed inset-0 z-20 bg-black/50 md:hidden"
            />
            <aside
              style={{ width: layout.sidebarWidth }}
              className="fixed inset-y-0 left-0 z-30 flex h-full max-w-[85vw] shrink-0 flex-col overflow-hidden border-r border-border/80 bg-background pt-[env(safe-area-inset-top)] pb-[env(safe-area-inset-bottom)] md:static md:z-auto md:max-w-none md:bg-sidebar/40 md:pt-0 md:pb-0"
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
                      onSelect={(idx) => {
                        setSelected(idx);
                        if (window.innerWidth < 768) {
                          setLayout((prev) => ({ ...prev, sidebarCollapsed: true }));
                        }
                      }}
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
                "hidden w-1 shrink-0 cursor-col-resize bg-transparent transition-colors hover:bg-primary/40 md:block",
                resizingSidebar && "bg-primary/60",
              )}
            />
          </>
        )}

        {/* Detail Pane — Full-bleed responsive canvas */}
        <main className="min-w-0 flex-1 overflow-y-auto p-3.5 sm:p-5 lg:p-6">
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

      {/* Footer (desktop only — hidden on mobile so it never sticks while scrolling) */}
      <footer className="hidden h-8 shrink-0 items-center justify-between border-t border-border/80 bg-card/20 px-5 text-[11px] text-muted-foreground md:flex">
        <span className="tabular-nums">
          {disks.length} drive{disks.length === 1 ? "" : "s"} · data via smartctl
          {version ? ` (${version})` : ""}
        </span>
        <span>
          Press F11 for fullscreen · Attribute detail &amp; self-tests may require admin
        </span>
      </footer>

      {/* Settings Page / Drawer */}
      <SettingsDrawer
        open={settingsOpen}
        onClose={() => setSettingsOpen(false)}
        presetId={themePresetId}
        mode={themeMode}
        onPresetChange={setThemePresetId}
        onModeChange={setThemeMode}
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
      {exitToast && (
        <div className="pointer-events-none fixed bottom-[calc(1.5rem+env(safe-area-inset-bottom))] left-1/2 z-50 -translate-x-1/2 rounded-full border border-border/80 bg-popover/95 px-4 py-2 text-xs font-medium text-popover-foreground shadow-lg backdrop-blur-sm">
          Press back again to exit
        </div>
      )}
    </div>
  );
}

import { useEffect, useMemo, useState } from "react";
import {
  ArrowLeft,
  ArrowUpCircle,
  Check,
  CheckCircle2,
  Download,
  LayoutGrid,
  Moon,
  Palette,
  RefreshCw,
  RotateCcw,
  Search,
  Settings,
  Sun,
  X,
  Zap,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Progress } from "@/components/ui/progress";
import { cn } from "@/lib/utils";
import {
  LAYOUT_PRESETS,
  type LayoutPresetId,
  type LayoutState,
} from "@/lib/layout";
import { THEME_PRESETS, type ThemeMode } from "@/lib/themes";

export interface UpdateInfo {
  currentVersion: string;
  latestVersion: string;
  updateAvailable: boolean;
  releaseNotes: string;
  releaseUrl: string;
  assetName: string | null;
  assetUrl: string | null;
  assetSize: number | null;
}

export interface UpdateProgress {
  downloaded: number;
  total: number;
  percent: number;
  speedBps: number;
  threads: number;
  stage: string;
  filePath: string | null;
}

function fmtBytes(n: number): string {
  if (n <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB"];
  let v = n;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v.toFixed(v >= 100 ? 0 : 1)} ${units[i]}`;
}

interface SettingsDrawerProps {
  open: boolean;
  onClose: () => void;
  presetId: string;
  mode: ThemeMode;
  onPresetChange: (id: string) => void;
  onModeChange: (mode: ThemeMode) => void;
  autoRefresh: boolean;
  onAutoRefreshChange: (v: boolean) => void;
  importing: boolean;
  importNote: string | null;
  onImportHds: () => void;
  layout: LayoutState;
  onSelectPreset: (presetId: LayoutPresetId) => void;
  onResetLayout: () => void;
  version: string | null;
  updateInfo: UpdateInfo | null;
  updateChecking: boolean;
  updateDownloading: boolean;
  updateProgress: UpdateProgress | null;
  updateError: string | null;
  onCheckUpdate: () => void;
  onInstallUpdate: () => void;
}

export function SettingsDrawer({
  open,
  onClose,
  presetId,
  mode,
  onPresetChange,
  onModeChange,
  autoRefresh,
  onAutoRefreshChange,
  importing,
  importNote,
  onImportHds,
  layout,
  onSelectPreset,
  onResetLayout,
  version,
  updateInfo,
  updateChecking,
  updateDownloading,
  updateProgress,
  updateError,
  onCheckUpdate,
  onInstallUpdate,
}: SettingsDrawerProps) {
  const [themeQuery, setThemeQuery] = useState("");

  useEffect(() => {
    if (!open) {
      setThemeQuery("");
      return;
    }
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [open, onClose]);

  const filteredThemes = useMemo(() => {
    const q = themeQuery.trim().toLowerCase();
    if (!q) return THEME_PRESETS;
    return THEME_PRESETS.filter(
      (p) =>
        p.name.toLowerCase().includes(q) ||
        p.fontLabel.toLowerCase().includes(q),
    );
  }, [themeQuery]);

  if (!open) return null;

  return (
    <div className="fixed inset-0 z-50 flex justify-end">
      {/* Backdrop (visible on desktop) */}
      <div
        className="fixed inset-0 hidden bg-black/50 backdrop-blur-[2px] transition-opacity md:block"
        onClick={onClose}
      />

      {/* Full-screen Settings Page on mobile, slide-over panel on desktop */}
      <aside className="relative z-10 flex h-full w-full flex-col bg-background pt-[env(safe-area-inset-top)] pb-[env(safe-area-inset-bottom)] text-foreground md:max-w-md md:border-l md:border-border md:bg-popover md:text-popover-foreground md:shadow-2xl">
        {/* Top Bar */}
        <div className="flex h-14 shrink-0 items-center justify-between border-b border-border/80 px-3 sm:px-5">
          <div className="flex items-center gap-2">
            <Button
              size="sm"
              variant="ghost"
              onClick={onClose}
              className="h-8 w-8 p-0 md:hidden"
              title="Back"
            >
              <ArrowLeft className="h-4 w-4" />
            </Button>
            <Settings className="hidden h-4 w-4 text-muted-foreground md:block" />
            <h2 className="text-sm font-semibold">Settings</h2>
          </div>
          <Button
            size="sm"
            variant="ghost"
            onClick={onClose}
            className="hidden h-8 w-8 p-0 md:inline-flex"
            title="Close"
          >
            <X className="h-4 w-4" />
          </Button>
        </div>

        {/* Scrollable Content */}
        <div className="flex-1 space-y-6 overflow-y-auto p-4 sm:p-5">
          {/* CUSTOMIZE SECTION (Appearance + Themes + Layouts) */}
          <section className="space-y-4">
            <div className="flex items-center gap-2 text-xs font-semibold uppercase tracking-wider text-muted-foreground">
              <Palette className="h-3.5 w-3.5" />
              <span>Customize</span>
            </div>

            {/* Light / Dark Mode */}
            <div className="rounded-xl border border-border/80 bg-card/60 p-3.5">
              <div className="mb-2.5 flex items-center justify-between">
                <span className="text-sm font-medium text-foreground">Appearance</span>
                <span className="text-xs text-muted-foreground">
                  {mode === "dark" ? "Dark mode" : "Light mode"}
                </span>
              </div>
              <div className="grid grid-cols-2 gap-2">
                <button
                  type="button"
                  onClick={() => onModeChange("light")}
                  className={cn(
                    "flex items-center justify-center gap-2 rounded-lg border px-3 py-2 text-xs font-medium transition-colors",
                    mode === "light"
                      ? "border-primary bg-accent text-accent-foreground"
                      : "border-border/80 bg-background/50 text-muted-foreground hover:bg-accent/50 hover:text-foreground",
                  )}
                >
                  <Sun className="h-3.5 w-3.5" />
                  Light
                </button>
                <button
                  type="button"
                  onClick={() => onModeChange("dark")}
                  className={cn(
                    "flex items-center justify-center gap-2 rounded-lg border px-3 py-2 text-xs font-medium transition-colors",
                    mode === "dark"
                      ? "border-primary bg-accent text-accent-foreground"
                      : "border-border/80 bg-background/50 text-muted-foreground hover:bg-accent/50 hover:text-foreground",
                  )}
                >
                  <Moon className="h-3.5 w-3.5" />
                  Dark
                </button>
              </div>
            </div>

            {/* Theme Presets */}
            <div className="rounded-xl border border-border/80 bg-card/60 p-3.5">
              <div className="mb-2.5 flex items-center justify-between">
                <span className="text-sm font-medium text-foreground">Themes</span>
                <span className="text-[11px] text-muted-foreground">
                  {THEME_PRESETS.length} presets
                </span>
              </div>

              <div className="relative mb-2.5">
                <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground" />
                <input
                  type="text"
                  value={themeQuery}
                  onChange={(e) => setThemeQuery(e.target.value)}
                  placeholder={`Search ${THEME_PRESETS.length} themes…`}
                  className="h-8 w-full rounded-lg border border-input bg-background/60 pl-8 pr-2.5 text-xs text-foreground placeholder:text-muted-foreground focus:border-ring focus:outline-none"
                />
              </div>

              <div className="max-h-60 space-y-1 overflow-y-auto pr-0.5">
                {filteredThemes.map((preset) => {
                  const isSelected = preset.id === presetId;
                  return (
                    <button
                      key={preset.id}
                      type="button"
                      onClick={() => onPresetChange(preset.id)}
                      className={cn(
                        "flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-2 text-left transition-colors",
                        isSelected
                          ? "bg-accent text-accent-foreground"
                          : "hover:bg-accent/60",
                      )}
                    >
                      <div className="min-w-0">
                        <div className="flex items-center gap-1.5 text-xs font-medium">
                          <span className="truncate">{preset.name}</span>
                          {isSelected && (
                            <Check className="h-3 w-3 shrink-0 text-primary" />
                          )}
                        </div>
                        <div className="truncate text-[10px] text-muted-foreground">
                          {preset.fontLabel}
                        </div>
                      </div>
                      <div className="flex shrink-0 items-center gap-1">
                        {preset.swatches.map((hex, i) => (
                          <span
                            key={i}
                            className="h-3 w-3 rounded-full border border-border/80 shadow-2xs"
                            style={{ backgroundColor: hex }}
                          />
                        ))}
                      </div>
                    </button>
                  );
                })}
                {filteredThemes.length === 0 && (
                  <div className="py-5 text-center text-xs text-muted-foreground">
                    No themes matching &ldquo;{themeQuery}&rdquo;
                  </div>
                )}
              </div>
            </div>

            {/* Dashboard Layouts */}
            <div className="space-y-2.5 rounded-xl border border-border/80 bg-card/60 p-3.5">
              <div className="flex items-center justify-between">
                <div className="flex items-center gap-1.5 text-sm font-medium text-foreground">
                  <LayoutGrid className="h-3.5 w-3.5 text-muted-foreground" />
                  <span>Dashboard Layout</span>
                </div>
                <Button
                  size="sm"
                  variant="ghost"
                  onClick={onResetLayout}
                  className="h-7 gap-1.5 px-2 text-xs text-muted-foreground hover:text-foreground"
                >
                  <RotateCcw className="h-3 w-3" />
                  Reset
                </Button>
              </div>

              <div className="grid grid-cols-2 gap-2">
                {LAYOUT_PRESETS.map((preset) => {
                  const active = layout.presetId === preset.id;
                  return (
                    <button
                      key={preset.id}
                      type="button"
                      onClick={() => onSelectPreset(preset.id)}
                      className={cn(
                        "rounded-lg border p-2.5 text-left transition-colors",
                        active
                          ? "border-primary bg-accent text-accent-foreground"
                          : "border-border/80 bg-background/40 hover:bg-accent/50",
                      )}
                    >
                      <div className="text-xs font-semibold">{preset.name}</div>
                      <div className="mt-0.5 text-[11px] leading-snug text-muted-foreground">
                        {preset.description}
                      </div>
                    </button>
                  );
                })}
              </div>
            </div>
          </section>

          {/* Monitoring Section */}
          <section className="space-y-3">
            <div className="flex items-center gap-2 text-xs font-semibold uppercase tracking-wider text-muted-foreground">
              <RefreshCw className="h-3.5 w-3.5" />
              <span>Monitoring</span>
            </div>

            <label className="flex cursor-pointer items-center justify-between rounded-xl border border-border/80 bg-card/60 p-3.5">
              <div className="pr-3">
                <div className="text-sm font-medium text-foreground">Auto-refresh</div>
                <div className="text-xs text-muted-foreground">
                  Poll drive sensors every 10 seconds while active
                </div>
              </div>
              <input
                type="checkbox"
                checked={autoRefresh}
                onChange={(e) => onAutoRefreshChange(e.target.checked)}
                className="h-4 w-4 shrink-0 rounded accent-primary"
              />
            </label>
          </section>

          {/* App Updates Section */}
          <section className="space-y-3">
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-2 text-xs font-semibold uppercase tracking-wider text-muted-foreground">
                <ArrowUpCircle className="h-3.5 w-3.5" />
                <span>App Updates</span>
              </div>
              <span className="font-mono text-[11px] text-muted-foreground">
                v{updateInfo?.currentVersion || "0.0.10"}
              </span>
            </div>

            <div className="rounded-xl border border-border/80 bg-card/60 p-3.5">
              {updateInfo?.updateAvailable ? (
                <div className="space-y-2.5">
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-sm font-semibold text-foreground">
                      DinoDisk v{updateInfo.latestVersion} available
                    </span>
                    {updateInfo.assetSize != null && (
                      <span className="rounded bg-muted px-1.5 py-0.5 text-[10px] font-medium text-muted-foreground tabular-nums">
                        {fmtBytes(updateInfo.assetSize)}
                      </span>
                    )}
                  </div>

                  {updateInfo.assetName && (
                    <div className="truncate font-mono text-[11px] text-muted-foreground">
                      {updateInfo.assetName}
                    </div>
                  )}

                  {updateDownloading && updateProgress && (
                    <div className="space-y-1.5 pt-1">
                      <Progress value={updateProgress.percent} className="h-2" />
                      <div className="flex items-center justify-between text-[11px] text-muted-foreground tabular-nums">
                        <span>
                          {fmtBytes(updateProgress.downloaded)} / {fmtBytes(updateProgress.total)} (
                          {updateProgress.percent.toFixed(0)}%)
                        </span>
                        <span className="inline-flex items-center gap-1 text-foreground/80">
                          <Zap className="h-3 w-3 text-emerald-400" />
                          {updateProgress.speedBps > 0
                            ? `${fmtBytes(updateProgress.speedBps)}/s`
                            : "Starting…"}
                          {updateProgress.threads > 1 && ` · ${updateProgress.threads}T`}
                        </span>
                      </div>
                    </div>
                  )}

                  {updateProgress?.stage === "launched" && (
                    <div className="rounded-lg border border-emerald-500/30 bg-emerald-500/10 px-2.5 py-1.5 text-xs text-emerald-400">
                      Installer launched! Follow the prompt to finish updating.
                    </div>
                  )}

                  <div className="flex items-center gap-2 pt-0.5">
                    <Button
                      size="sm"
                      onClick={onInstallUpdate}
                      disabled={updateDownloading || !updateInfo.assetUrl}
                      className="flex-1"
                    >
                      <Download className={cn("h-3.5 w-3.5", updateDownloading && "animate-bounce")} />
                      {updateDownloading ? "Downloading…" : "Download & Install"}
                    </Button>
                    <Button
                      size="sm"
                      variant="outline"
                      onClick={onCheckUpdate}
                      disabled={updateChecking || updateDownloading}
                      className="px-2.5"
                      title="Recheck"
                    >
                      <RefreshCw className={cn("h-3.5 w-3.5", updateChecking && "animate-spin")} />
                    </Button>
                  </div>
                </div>
              ) : (
                <div className="flex items-center justify-between gap-3">
                  <div className="flex items-center gap-2 text-xs text-muted-foreground">
                    <CheckCircle2 className="h-4 w-4 shrink-0 text-emerald-400" />
                    <span>
                      {updateInfo
                        ? `Up to date (v${updateInfo.currentVersion})`
                        : "Check GitHub for new releases"}
                    </span>
                  </div>
                  <Button
                    size="sm"
                    variant="outline"
                    onClick={onCheckUpdate}
                    disabled={updateChecking}
                    className="h-7 shrink-0 px-2.5 text-xs"
                  >
                    <RefreshCw className={cn("h-3 w-3", updateChecking && "animate-spin")} />
                    {updateChecking ? "Checking…" : "Check"}
                  </Button>
                </div>
              )}

              {updateError && (
                <div className="mt-2.5 rounded-lg border border-red-500/30 bg-red-500/10 px-2.5 py-1.5 text-xs text-red-400">
                  {updateError}
                </div>
              )}
            </div>
          </section>

          {/* Data Import (Hard Disk Sentinel) */}
          <section className="space-y-3">
            <div className="flex items-center gap-2 text-xs font-semibold uppercase tracking-wider text-muted-foreground">
              <Download className="h-3.5 w-3.5" />
              <span>Data Import</span>
            </div>

            <div className="rounded-xl border border-border/80 bg-card/60 p-3.5">
              <div className="text-sm font-medium text-foreground">
                Hard Disk Sentinel History
              </div>
              <p className="mt-1 text-xs leading-relaxed text-muted-foreground">
                Import daily average &amp; maximum temperature history from an existing Hard Disk
                Sentinel{" "}
                <code className="rounded bg-muted px-1 py-0.5 text-[11px]">HDSentinel.sta</code>{" "}
                database.
              </p>
              <div className="mt-3 flex items-center gap-2.5">
                <Button size="sm" variant="outline" onClick={onImportHds} disabled={importing}>
                  <Download className={cn("h-3.5 w-3.5", importing && "animate-pulse")} />
                  {importing ? "Importing…" : "Import HDS History"}
                </Button>
              </div>
              {importNote && (
                <div className="mt-2.5 rounded-lg border border-border/70 bg-muted/50 px-2.5 py-1.5 text-xs text-foreground/90">
                  {importNote}
                </div>
              )}
            </div>
          </section>
        </div>

        {/* Footer Info inside Settings */}
        <div className="border-t border-border/80 px-4 py-3 text-[11px] text-muted-foreground sm:px-5">
          <div className="flex items-center justify-between gap-2">
            <span className="shrink-0">DinoDisk v{updateInfo?.currentVersion || "0.0.10"}</span>
            <span className="truncate font-mono">{version || "smartctl"}</span>
          </div>
        </div>
      </aside>
    </div>
  );
}

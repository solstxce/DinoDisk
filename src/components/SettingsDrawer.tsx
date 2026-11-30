import { useEffect } from "react";
import {
  Download,
  RotateCcw,
  Settings,
  X,
  LayoutGrid,
  RefreshCw,
  ArrowUpCircle,
  Zap,
  CheckCircle2,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Progress } from "@/components/ui/progress";
import { cn } from "@/lib/utils";
import {
  LAYOUT_PRESETS,
  type LayoutPresetId,
  type LayoutState,
} from "@/lib/layout";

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
  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [open, onClose]);

  if (!open) return null;

  return (
    <div className="fixed inset-0 z-50 flex justify-end">
      {/* Backdrop */}
      <div
        className="fixed inset-0 bg-black/50 backdrop-blur-[2px] transition-opacity"
        onClick={onClose}
      />

      {/* Drawer Panel */}
      <aside className="relative z-10 flex h-full w-full max-w-sm flex-col border-l border-border bg-popover text-popover-foreground shadow-2xl">
        <div className="flex h-14 shrink-0 items-center justify-between border-b border-border/80 px-5">
          <div className="flex items-center gap-2">
            <Settings className="h-4 w-4 text-muted-foreground" />
            <h2 className="text-sm font-semibold">Settings</h2>
          </div>
          <Button size="sm" variant="ghost" onClick={onClose} className="h-8 w-8 p-0">
            <X className="h-4 w-4" />
          </Button>
        </div>

        <div className="flex-1 space-y-6 overflow-y-auto p-5">
          {/* App Updates Section */}
          <section className="space-y-3">
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-2 text-xs font-semibold uppercase tracking-wider text-muted-foreground">
                <ArrowUpCircle className="h-3.5 w-3.5" />
                <span>App Updates</span>
              </div>
              <span className="font-mono text-[11px] text-muted-foreground">
                v{updateInfo?.currentVersion || "0.0.7"}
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

          {/* Monitoring Section */}
          <section className="space-y-3">
            <div className="flex items-center gap-2 text-xs font-semibold uppercase tracking-wider text-muted-foreground">
              <RefreshCw className="h-3.5 w-3.5" />
              <span>Monitoring</span>
            </div>

            <label className="flex cursor-pointer items-center justify-between rounded-xl border border-border/80 bg-card/60 p-3.5">
              <div>
                <div className="text-sm font-medium text-foreground">Auto-refresh</div>
                <div className="text-xs text-muted-foreground">
                  Poll drive sensors every 60 seconds while active
                </div>
              </div>
              <input
                type="checkbox"
                checked={autoRefresh}
                onChange={(e) => onAutoRefreshChange(e.target.checked)}
                className="h-4 w-4 rounded accent-primary"
              />
            </label>
          </section>

          {/* Layout Presets Section */}
          <section className="space-y-3">
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-2 text-xs font-semibold uppercase tracking-wider text-muted-foreground">
                <LayoutGrid className="h-3.5 w-3.5" />
                <span>Dashboard Layouts</span>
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
                      "rounded-xl border p-3 text-left transition-colors",
                      active
                        ? "border-primary bg-accent text-accent-foreground"
                        : "border-border/80 bg-card/50 hover:bg-accent/50",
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
            <p className="text-[11px] text-muted-foreground">
              Tip: Toggle <span className="font-medium text-foreground">Customize</span> on the
              Overview tab to drag &amp; resize individual tiles, or drag the sidebar divider.
            </p>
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

        {/* Footer Info */}
        <div className="border-t border-border/80 px-5 py-3 text-[11px] text-muted-foreground">
          <div className="flex items-center justify-between">
            <span>DinoDisk v{updateInfo?.currentVersion || "0.0.7"}</span>
            <span className="truncate font-mono">{version || "smartctl"}</span>
          </div>
        </div>
      </aside>
    </div>
  );
}

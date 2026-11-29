import { useEffect } from "react";
import { Download, RotateCcw, Settings, X, LayoutGrid, RefreshCw } from "lucide-react";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import {
  LAYOUT_PRESETS,
  type LayoutPresetId,
  type LayoutState,
} from "@/lib/layout";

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
                Sentinel <code className="rounded bg-muted px-1 py-0.5 text-[11px]">HDSentinel.sta</code>{" "}
                database.
              </p>
              <div className="mt-3 flex items-center gap-2.5">
                <Button
                  size="sm"
                  variant="outline"
                  onClick={onImportHds}
                  disabled={importing}
                >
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
            <span>DinoDisk v0.0.3</span>
            <span className="truncate font-mono">{version || "smartctl"}</span>
          </div>
        </div>
      </aside>
    </div>
  );
}

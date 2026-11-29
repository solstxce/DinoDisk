import { memo } from "react";
import { Cpu, HardDrive, AlertTriangle } from "lucide-react";
import { cn } from "@/lib/utils";
import type { DiskInfo } from "@/types";
import type { TempSample } from "@/lib/history";
import { TempSparkline } from "@/components/TempCharts";
import {
  formatCapacity,
  formatHours,
  keyAttribute,
  statusMeta,
  tempClass,
  driveTypeLabel,
} from "@/lib/format";

interface DiskCardProps {
  disk: DiskInfo;
  index: number;
  selected: boolean;
  onSelect: (index: number) => void;
  samples: TempSample[];
}

function statusDotClass(status: DiskInfo["status"]): string {
  switch (status) {
    case "good":
      return "bg-emerald-400";
    case "warning":
      return "bg-amber-400";
    case "critical":
      return "bg-red-400";
    default:
      return "bg-zinc-500";
  }
}

function accentBarClass(status: DiskInfo["status"]): string {
  switch (status) {
    case "good":
      return "bg-emerald-400";
    case "warning":
      return "bg-amber-400";
    case "critical":
      return "bg-red-400";
    default:
      return "bg-zinc-400";
  }
}

export const DiskCard = memo(function DiskCard({
  disk,
  index,
  selected,
  onSelect,
  samples,
}: DiskCardProps) {
  const status = statusMeta(disk);
  const reallocated = keyAttribute(disk, 5);
  const pending = keyAttribute(disk, 197);
  const displayName = disk.model || disk.infoName || disk.device;
  const DriveIcon = disk.isSsd ? Cpu : HardDrive;

  const hasSectorWarning =
    !disk.isSsd && ((reallocated != null && reallocated > 0) || (pending != null && pending > 0));

  return (
    <button
      type="button"
      onClick={() => onSelect(index)}
      className={cn(
        "theme-card group relative flex w-full min-w-0 flex-col overflow-hidden rounded-xl border p-3.5 text-left transition-all",
        "focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/60",
        selected
          ? "border-primary/60 bg-card"
          : "border-border/80 bg-card/55 hover:border-border hover:bg-card/85",
      )}
    >
      {/* Left active indicator bar */}
      <span
        aria-hidden
        className={cn(
          "absolute inset-y-2.5 left-0 w-[3px] rounded-r-full transition-opacity",
          accentBarClass(disk.status),
          selected ? "opacity-100" : "opacity-0 group-hover:opacity-40",
        )}
      />

      {/* Top row: Icon + Title/Meta + Temperature */}
      <div className="flex w-full min-w-0 items-start justify-between gap-2.5">
        <div className="flex min-w-0 flex-1 items-start gap-2.5">
          <div
            className={cn(
              "mt-0.5 flex h-8 w-8 shrink-0 items-center justify-center rounded-lg border transition-colors",
              selected
                ? "border-foreground/15 bg-accent text-foreground"
                : "border-border/70 bg-muted/40 text-muted-foreground",
            )}
          >
            <DriveIcon className="h-4 w-4" />
          </div>
          <div className="min-w-0 flex-1">
            <div
              className="truncate text-[13px] font-semibold leading-snug text-foreground"
              title={displayName}
            >
              {displayName}
            </div>
            <div
              className="mt-0.5 truncate text-[11px] leading-tight text-muted-foreground"
              title={`${driveTypeLabel(disk)} · ${formatCapacity(disk.capacityBytes)} · ${disk.device}`}
            >
              {driveTypeLabel(disk)} · {formatCapacity(disk.capacityBytes)} · {disk.device}
            </div>
          </div>
        </div>

        <span
          className={cn(
            "inline-flex shrink-0 items-center rounded-md border px-2 py-0.5 text-xs font-semibold tabular-nums",
            tempClass(disk.temperature),
          )}
        >
          {disk.temperature != null ? `${Math.round(disk.temperature)}°C` : "—"}
        </span>
      </div>

      {/* Sparkline */}
      <div className="mt-2.5 w-full">
        <TempSparkline samples={samples} current={disk.temperature} />
      </div>

      {/* Bottom row: Status + Alerts + Power-on */}
      <div className="mt-2 flex w-full min-w-0 items-center justify-between gap-2 border-t border-border/50 pt-2 text-[11px]">
        <div className="flex min-w-0 items-center gap-2">
          <span className="inline-flex shrink-0 items-center gap-1.5 font-medium text-foreground/90">
            <span className={cn("h-1.5 w-1.5 rounded-full", statusDotClass(disk.status))} />
            {status.label}
          </span>

          {disk.nvme && disk.nvme.percentageUsed != null && (
            <span className="truncate rounded bg-muted/60 px-1.5 py-0.5 text-[10px] font-medium text-muted-foreground tabular-nums">
              {Math.round(disk.nvme.percentageUsed)}% wear
            </span>
          )}

          {hasSectorWarning && (
            <span className="inline-flex shrink-0 items-center gap-1 rounded bg-amber-500/15 px-1.5 py-0.5 text-[10px] font-medium text-amber-400">
              <AlertTriangle className="h-2.5 w-2.5" />
              Sectors
            </span>
          )}
        </div>

        <span className="shrink-0 text-muted-foreground tabular-nums">
          {formatHours(disk.powerOnHours)}
        </span>
      </div>

      {disk.error && (
        <div
          className="mt-2 line-clamp-2 w-full rounded-md border border-red-500/25 bg-red-500/10 px-2 py-1 text-[11px] text-red-400"
          title={disk.error}
        >
          {disk.error}
        </div>
      )}
    </button>
  );
});

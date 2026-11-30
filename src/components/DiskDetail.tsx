import { useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  Thermometer,
  ShieldCheck,
  ShieldAlert,
  HardDrive,
  Clock,
  Activity,
  Cpu,
  Play,
  Square,
  GripVertical,
  Columns3,
  SlidersHorizontal,
  RotateCcw,
} from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { TempChart, ThermalGauge, PercentGauge } from "@/components/TempCharts";
import { cn } from "@/lib/utils";
import type { DiskInfo } from "@/types";
import type { TempSample } from "@/lib/history";
import {
  LAYOUT_PRESETS,
  TILE_LABELS,
  clampHeight,
  clampSpan,
  cycleTileSpan,
  reorderTiles,
  type LayoutPresetId,
  type TileConfig,
  type TileId,
} from "@/lib/layout";
import {
  formatCapacity,
  formatHours,
  formatNumber,
  formatNvmeDataUnits,
  keyAttribute,
  statusMeta,
  tempClass,
  driveTypeLabel,
} from "@/lib/format";

function SpecRow({
  label,
  value,
  mono = false,
  highlight,
}: {
  label: string;
  value: string;
  mono?: boolean;
  highlight?: "warn" | "danger";
}) {
  return (
    <div className="flex items-center justify-between gap-4 border-b border-border/50 py-2 text-sm last:border-b-0">
      <span className="shrink-0 text-muted-foreground">{label}</span>
      <span
        className={cn(
          "min-w-0 truncate text-right font-medium tabular-nums",
          mono && "font-mono text-xs",
          highlight === "warn" && "text-amber-400",
          highlight === "danger" && "text-red-400",
        )}
        title={value}
      >
        {value}
      </span>
    </div>
  );
}

function KpiCard({
  icon: Icon,
  label,
  value,
  sub,
  badgeClass,
}: {
  icon: React.ComponentType<{ className?: string }>;
  label: string;
  value: string;
  sub: string;
  badgeClass?: string;
}) {
  return (
    <div className="theme-card rounded-xl border border-border/80 bg-card p-3.5">
      <div className="flex items-center justify-between gap-2">
        <span className="text-xs font-medium text-muted-foreground">{label}</span>
        <div
          className={cn(
            "flex h-7 w-7 items-center justify-center rounded-lg border border-border/70 bg-muted/40 text-muted-foreground",
            badgeClass,
          )}
        >
          <Icon className="h-3.5 w-3.5" />
        </div>
      </div>
      <div className="mt-2 text-xl font-semibold tracking-tight tabular-nums text-foreground">
        {value}
      </div>
      <div className="mt-0.5 truncate text-xs text-muted-foreground">{sub}</div>
    </div>
  );
}

type ResizeAxis = "x" | "y" | "xy";

interface ActiveResize {
  tileId: TileId;
  axis: ResizeAxis;
  startX: number;
  startY: number;
  startSpan: number;
  startHeight: number;
  colWidth: number;
}

interface DiskDetailProps {
  disk: DiskInfo;
  samples: TempSample[];
  presetId: LayoutPresetId;
  tiles: TileConfig[];
  onSelectPreset: (id: LayoutPresetId) => void;
  onTilesChange: (tiles: TileConfig[]) => void;
  onResetLayout: () => void;
}

export function DiskDetail({
  disk,
  samples,
  presetId,
  tiles,
  onSelectPreset,
  onTilesChange,
  onResetLayout,
}: DiskDetailProps) {
  const status = statusMeta(disk);
  const [tab, setTab] = useState("overview");
  const [editMode, setEditMode] = useState(false);
  const [dragId, setDragId] = useState<TileId | null>(null);
  const [overId, setOverId] = useState<TileId | null>(null);
  const [resizing, setResizing] = useState<ActiveResize | null>(null);
  const gridRef = useRef<HTMLDivElement>(null);
  const tilesRef = useRef(tiles);
  tilesRef.current = tiles;
  const [testMsg, setTestMsg] = useState<string | null>(null);
  const [testBusy, setTestBusy] = useState(false);

  // Live mouse-drag tile resizing (right edge, bottom edge, bottom-right corner)
  useEffect(() => {
    if (!resizing) return;

    const cursor =
      resizing.axis === "x"
        ? "ew-resize"
        : resizing.axis === "y"
          ? "ns-resize"
          : "nwse-resize";
    document.body.style.cursor = cursor;
    document.body.style.userSelect = "none";

    const onMove = (e: MouseEvent) => {
      const dx = e.clientX - resizing.startX;
      const dy = e.clientY - resizing.startY;

      const next = tilesRef.current.map((t) => {
        if (t.id !== resizing.tileId) return t;
        const updated = { ...t };
        if (resizing.axis === "x" || resizing.axis === "xy") {
          const deltaCols = Math.round(dx / Math.max(40, resizing.colWidth));
          updated.span = clampSpan(resizing.startSpan + deltaCols);
        }
        if (resizing.axis === "y" || resizing.axis === "xy") {
          updated.heightPx = clampHeight(resizing.startHeight + dy);
        }
        return updated;
      });
      onTilesChange(next);
    };

    const onUp = () => setResizing(null);

    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
    return () => {
      document.body.style.cursor = "";
      document.body.style.userSelect = "";
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
  }, [resizing, onTilesChange]);

  function beginResize(
    e: React.MouseEvent,
    tile: TileConfig,
    axis: ResizeAxis,
    tileEl: HTMLElement | null,
  ) {
    e.preventDefault();
    e.stopPropagation();
    const gridW = gridRef.current?.getBoundingClientRect().width ?? 960;
    const rect = tileEl?.getBoundingClientRect();
    setResizing({
      tileId: tile.id,
      axis,
      startX: e.clientX,
      startY: e.clientY,
      startSpan: tile.span,
      startHeight: tile.heightPx ?? Math.round(rect?.height ?? 280),
      colWidth: gridW / 12,
    });
  }

  useEffect(() => {
    setTestMsg(null);
    if (tab === "attributes" && disk.attributes.length === 0) {
      setTab("overview");
    } else if (tab === "nvme" && !disk.nvme) {
      setTab("overview");
    }
  }, [disk.device, disk.attributes.length, disk.nvme, tab]);

  async function startTest(kind: string) {
    setTestBusy(true);
    setTestMsg(null);
    try {
      const out = await invoke<string>("run_self_test", {
        args: { device: disk.device, devType: disk.devType, kind },
      });
      setTestMsg(out.split("\n").slice(-6).join("\n").trim());
    } catch (e) {
      setTestMsg(String(e));
    } finally {
      setTestBusy(false);
    }
  }

  const reallocated = keyAttribute(disk, 5);
  const pending = keyAttribute(disk, 197);
  const offlineUncorrectable = keyAttribute(disk, 198);
  const reportedUncorrectable = keyAttribute(disk, 187);
  const udmaCrc = keyAttribute(disk, 199);
  const loadCycles = keyAttribute(disk, 193);

  const SmartIcon = disk.smartPassed === false ? ShieldAlert : ShieldCheck;
  const DriveIcon = disk.isSsd ? Cpu : HardDrive;

  function renderTileContent(tile: TileConfig): ReactNode {
    switch (tile.id) {
      case "kpis": {
        const cols =
          tile.span <= 4
            ? "grid-cols-1"
            : tile.span <= 8
              ? "grid-cols-2"
              : "grid-cols-2 xl:grid-cols-4";
        return (
          <div className={cn("grid gap-3", cols)}>
            <KpiCard
              icon={Thermometer}
              label="Temperature"
              value={disk.temperature != null ? `${Math.round(disk.temperature)}°C` : "—"}
              sub={
                disk.temperature == null
                  ? "Sensor unavailable"
                  : disk.temperature >= 55
                    ? "Hot — check airflow"
                    : disk.temperature >= 45
                      ? "Warm operating temp"
                      : "Optimal thermal range"
              }
              badgeClass={tempClass(disk.temperature)}
            />
            <KpiCard
              icon={SmartIcon}
              label="SMART Health"
              value={
                disk.smartPassed
                  ? "PASSED"
                  : disk.smartPassed === false
                    ? "FAILED"
                    : "Unknown"
              }
              sub={
                disk.nvme?.percentageUsed != null
                  ? `${Math.round(disk.nvme.percentageUsed)}% drive wear used`
                  : `${disk.attributes.length} SMART attributes`
              }
              badgeClass={status.className}
            />
            <KpiCard
              icon={HardDrive}
              label="Capacity"
              value={formatCapacity(disk.capacityBytes)}
              sub={
                disk.isSsd
                  ? `${driveTypeLabel(disk)} · Solid state`
                  : disk.rotationRate
                    ? `${formatNumber(disk.rotationRate)} RPM HDD`
                    : "Spinning HDD"
              }
            />
            <KpiCard
              icon={Clock}
              label="Power-On Time"
              value={formatHours(disk.powerOnHours)}
              sub={
                disk.powerCycles != null
                  ? `${formatNumber(disk.powerCycles)} power cycles`
                  : "Cycle count unavailable"
              }
            />
          </div>
        );
      }

      case "temp-chart":
        return (
          <div className="theme-card flex h-full flex-col rounded-xl border border-border/80 bg-card p-4">
            <div className="mb-3 flex shrink-0 items-center justify-between">
              <div className="flex items-center gap-2">
                <Activity className="h-4 w-4 text-muted-foreground" />
                <h3 className="text-sm font-medium text-foreground">Temperature Trend</h3>
              </div>
              <span className="text-xs text-muted-foreground tabular-nums">
                {samples.length} sample{samples.length === 1 ? "" : "s"}
              </span>
            </div>
            <div className="min-h-0 flex-1">
              <TempChart
                samples={samples}
                current={disk.temperature}
                compact={!tile.heightPx}
                fillHeight={Boolean(tile.heightPx)}
              />
            </div>
          </div>
        );

      case "thermal-gauge":
        return (
          <div className="theme-card flex h-full flex-col justify-between rounded-xl border border-border/80 bg-card p-4">
            <div className="flex items-center gap-2">
              <Thermometer className="h-4 w-4 text-muted-foreground" />
              <h3 className="text-sm font-medium text-foreground">Thermal Gauge</h3>
            </div>
            <div className="my-auto py-2">
              <ThermalGauge temperature={disk.temperature} />
            </div>
            <div className="grid grid-cols-3 gap-1.5 border-t border-border/50 pt-3 text-center text-[11px]">
              <div className="rounded-md bg-emerald-500/10 py-1 text-emerald-400">
                &lt;45°C
              </div>
              <div className="rounded-md bg-amber-500/10 py-1 text-amber-400">
                45–54°C
              </div>
              <div className="rounded-md bg-red-500/10 py-1 text-red-400">
                ≥55°C
              </div>
            </div>
          </div>
        );

      case "specs":
        return (
          <div className="theme-card h-full rounded-xl border border-border/80 bg-card p-4">
            <h3 className="mb-2 text-sm font-medium text-foreground">Drive Specifications</h3>
            <div className={cn("grid gap-x-8", tile.span >= 8 ? "sm:grid-cols-2" : "grid-cols-1")}>
              <div>
                <SpecRow label="Serial Number" value={disk.serial || "—"} mono />
                <SpecRow label="Firmware" value={disk.firmware || "—"} mono />
                <SpecRow label="Protocol" value={disk.protocol || disk.devType} />
              </div>
              <div>
                <SpecRow label="Interface" value={disk.infoName || "—"} mono />
                <SpecRow
                  label="Media Type"
                  value={
                    disk.isSsd
                      ? "Solid State Drive"
                      : disk.rotationRate
                        ? `${formatNumber(disk.rotationRate)} RPM`
                        : "Spinning (rate not reported)"
                  }
                />
                <SpecRow label="Device Path" value={disk.device} mono />
              </div>
            </div>
          </div>
        );

      case "health":
        if (disk.nvme) {
          return (
            <div className="theme-card h-full rounded-xl border border-border/80 bg-card p-4">
              <h3 className="mb-2 text-sm font-medium text-foreground">NVMe Health Summary</h3>
              <div className={cn("grid gap-x-8", tile.span >= 8 ? "sm:grid-cols-2" : "grid-cols-1")}>
                <div>
                  <SpecRow
                    label="Wear used"
                    value={
                      disk.nvme.percentageUsed != null
                        ? `${Math.round(disk.nvme.percentageUsed)}%`
                        : "—"
                    }
                  />
                  <SpecRow
                    label="Available spare"
                    value={
                      disk.nvme.availableSpare != null
                        ? `${Math.round(disk.nvme.availableSpare)}%`
                        : "—"
                    }
                  />
                  <SpecRow
                    label="Media errors"
                    value={formatNumber(disk.nvme.mediaErrors)}
                    highlight={
                      disk.nvme.mediaErrors && disk.nvme.mediaErrors > 0 ? "danger" : undefined
                    }
                  />
                </div>
                <div>
                  <SpecRow
                    label="Data written"
                    value={formatNvmeDataUnits(disk.nvme.dataUnitsWritten)}
                  />
                  <SpecRow
                    label="Data read"
                    value={formatNvmeDataUnits(disk.nvme.dataUnitsRead)}
                  />
                  <SpecRow
                    label="Critical warning"
                    value={disk.nvme.criticalWarning.toString()}
                    highlight={disk.nvme.criticalWarning > 0 ? "danger" : undefined}
                  />
                </div>
              </div>
            </div>
          );
        }
        return (
          <div className="theme-card h-full rounded-xl border border-border/80 bg-card p-4">
            <h3 className="mb-2 text-sm font-medium text-foreground">
              Mechanical &amp; Sector Health
            </h3>
            {disk.attributes.length > 0 ? (
              <div
                className={cn(
                  "grid gap-x-8",
                  tile.span >= 8 ? "sm:grid-cols-2" : "grid-cols-1",
                )}
              >
                <div>
                  <SpecRow
                    label="Reallocated sectors"
                    value={formatNumber(reallocated)}
                    highlight={reallocated && reallocated > 0 ? "danger" : undefined}
                  />
                  <SpecRow
                    label="Pending sectors"
                    value={formatNumber(pending)}
                    highlight={pending && pending > 0 ? "warn" : undefined}
                  />
                  <SpecRow
                    label="Offline uncorrectable"
                    value={formatNumber(offlineUncorrectable)}
                    highlight={
                      offlineUncorrectable && offlineUncorrectable > 0 ? "danger" : undefined
                    }
                  />
                </div>
                <div>
                  <SpecRow
                    label="Reported uncorrectable"
                    value={formatNumber(reportedUncorrectable)}
                    highlight={
                      reportedUncorrectable && reportedUncorrectable > 0 ? "warn" : undefined
                    }
                  />
                  <SpecRow label="UDMA CRC errors" value={formatNumber(udmaCrc)} />
                  <SpecRow label="Load cycle count" value={formatNumber(loadCycles)} />
                </div>
              </div>
            ) : (
              <p className="py-4 text-xs text-muted-foreground">
                No extended SMART sector attributes reported for this drive.
              </p>
            )}
          </div>
        );
    }
  }

  const hasAttributes = disk.attributes.length > 0;
  const hasNvme = Boolean(disk.nvme);
  const supportsSelfTests = true;

  useEffect(() => {
    if (
      (tab === "nvme" && !hasNvme) ||
      (tab === "attributes" && !hasAttributes) ||
      (tab === "tests" && !supportsSelfTests)
    ) {
      setTab("overview");
    }
  }, [tab, hasNvme, hasAttributes, supportsSelfTests]);

  useEffect(() => {
    if (tab === "overview") return;
    const onBack = (e: Event) => {
      if (e.defaultPrevented) return;
      e.preventDefault();
      setTab("overview");
    };
    window.addEventListener("dinodisk-back", onBack);
    return () => window.removeEventListener("dinodisk-back", onBack);
  }, [tab]);

  return (
    <div className="w-full space-y-5">
      {/* Header */}
      <div className="flex flex-wrap items-start justify-between gap-4 border-b border-border/70 pb-4">
        <div className="flex min-w-0 items-start gap-3">
          <div className="mt-0.5 flex h-10 w-10 shrink-0 items-center justify-center rounded-xl border border-border/80 bg-card text-foreground">
            <DriveIcon className="h-5 w-5" />
          </div>
          <div className="min-w-0">
            <h2 className="truncate text-lg font-semibold tracking-tight text-foreground">
              {disk.model || disk.infoName || disk.device}
            </h2>
            <p className="mt-0.5 flex flex-wrap items-center gap-x-2 gap-y-0.5 text-xs text-muted-foreground">
              {disk.family && <span>{disk.family}</span>}
              {disk.family && <span className="opacity-40">·</span>}
              <span className="font-mono">{disk.device}</span>
              <span className="opacity-40">·</span>
              <span>{driveTypeLabel(disk)}</span>
              {disk.serial && (
                <>
                  <span className="opacity-40">·</span>
                  <span className="font-mono">S/N {disk.serial}</span>
                </>
              )}
            </p>
          </div>
        </div>

        <div className="flex shrink-0 items-center gap-2">
          {typeof navigator !== "undefined" &&
            /Windows/i.test(navigator.userAgent) &&
            disk.attributes.length === 0 &&
            !disk.nvme &&
            disk.temperature == null && (
            <Button
              size="sm"
              variant="outline"
              onClick={() => invoke("restart_as_admin").catch(() => {})}
              className="h-7 gap-1.5 border-amber-500/40 bg-amber-500/10 text-xs text-amber-400 hover:bg-amber-500/20 hover:text-amber-300"
              title="Windows requires Administrator privileges to read SATA SMART attributes and live temperature"
            >
              <ShieldAlert className="h-3.5 w-3.5" />
              Run as Admin
            </Button>
          )}
          <span
            className={cn(
              "inline-flex shrink-0 items-center gap-1.5 rounded-lg border px-3 py-1 text-xs font-semibold",
              status.className,
            )}
          >
            <span
              className={cn(
                "h-2 w-2 rounded-full",
                disk.status === "good"
                  ? "bg-emerald-400"
                  : disk.status === "warning"
                    ? "bg-amber-400"
                    : disk.status === "critical"
                      ? "bg-red-400"
                      : "bg-zinc-400",
              )}
            />
            {status.label}
          </span>
        </div>
      </div>

      {/* Tabs + Layout Controls */}
      <Tabs value={tab} onValueChange={setTab}>
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="no-scrollbar w-full overflow-x-auto sm:w-auto">
            <TabsList className="w-max bg-muted/50">
              <TabsTrigger value="overview">Overview</TabsTrigger>
              <TabsTrigger value="temperature">Temperature</TabsTrigger>
              {hasAttributes && (
                <TabsTrigger value="attributes">
                  Attributes
                  <span className="ml-1.5 rounded bg-background/70 px-1.5 py-0.2 text-[10px] text-muted-foreground tabular-nums">
                    {disk.attributes.length}
                  </span>
                </TabsTrigger>
              )}
              {hasNvme && (
                <TabsTrigger value="nvme">NVMe Health</TabsTrigger>
              )}
              {supportsSelfTests && (
                <TabsTrigger value="tests">Self-tests</TabsTrigger>
              )}
            </TabsList>
          </div>

          {tab === "overview" && (
            <div className="hidden flex-wrap items-center gap-2 md:flex">
              <div className="inline-flex items-center rounded-lg border border-border/70 bg-muted/30 p-0.5">
                {LAYOUT_PRESETS.map((p) => (
                  <button
                    key={p.id}
                    type="button"
                    onClick={() => onSelectPreset(p.id)}
                    className={cn(
                      "rounded-md px-2.5 py-1 text-xs font-medium transition-colors",
                      presetId === p.id
                        ? "bg-background text-foreground shadow-xs"
                        : "text-muted-foreground hover:text-foreground",
                    )}
                    title={p.description}
                  >
                    {p.name}
                  </button>
                ))}
              </div>

              <Button
                size="sm"
                variant={editMode ? "default" : "outline"}
                onClick={() => setEditMode((v) => !v)}
                className="h-8 gap-1.5 text-xs"
              >
                <SlidersHorizontal className="h-3.5 w-3.5" />
                {editMode ? "Done" : "Customize"}
              </Button>

              {editMode && (
                <Button
                  size="sm"
                  variant="ghost"
                  onClick={onResetLayout}
                  className="h-8 gap-1 px-2 text-xs text-muted-foreground hover:text-foreground"
                  title="Reset tiles to preset default"
                >
                  <RotateCcw className="h-3.5 w-3.5" />
                </Button>
              )}
            </div>
          )}
        </div>

        {/* OVERVIEW TAB — Modular 12-Column Dynamically Resizable Tile Grid */}
        <TabsContent value="overview" className="mt-4">
          {editMode && (
            <div className="mb-3 flex items-center justify-between rounded-lg border border-dashed border-primary/50 bg-primary/5 px-3 py-2 text-xs text-muted-foreground">
              <span>
                Drag any tile to reorder, or grab any tile&apos;s <strong className="text-foreground">right edge, bottom edge, or bottom-right corner</strong> to resize freely. Double-click the corner to reset height.
              </span>
            </div>
          )}

          <div ref={gridRef} className="grid grid-cols-12 gap-4">
            {tiles.map((tile) => {
              const isDragging = dragId === tile.id;
              const isDropTarget = overId === tile.id && dragId != null && dragId !== tile.id;
              const isThisResizing = resizing?.tileId === tile.id;
              const tileStyle: CSSProperties = {
                ["--tile-span" as string]: tile.span,
                ...(tile.heightPx ? { height: `${tile.heightPx}px` } : {}),
              };

              return (
                <div
                  key={tile.id}
                  style={tileStyle}
                  draggable={editMode && !resizing}
                  onDragStart={() => setDragId(tile.id)}
                  onDragOver={(e) => {
                    if (!editMode || resizing) return;
                    e.preventDefault();
                    if (overId !== tile.id) setOverId(tile.id);
                  }}
                  onDragLeave={() => {
                    if (overId === tile.id) setOverId(null);
                  }}
                  onDrop={(e) => {
                    e.preventDefault();
                    if (dragId && dragId !== tile.id) {
                      onTilesChange(reorderTiles(tiles, dragId, tile.id));
                    }
                    setDragId(null);
                    setOverId(null);
                  }}
                  onDragEnd={() => {
                    setDragId(null);
                    setOverId(null);
                  }}
                  className={cn(
                    "group/tile relative col-span-12 flex flex-col transition-shadow lg:[grid-column:span_var(--tile-span)/span_var(--tile-span)]",
                    editMode && "cursor-grab active:cursor-grabbing",
                    isDragging && "scale-[0.99] opacity-45",
                    isDropTarget && "rounded-xl ring-2 ring-primary ring-offset-2 ring-offset-background",
                    isThisResizing && "z-20 rounded-xl ring-2 ring-primary/80",
                  )}
                >
                  {editMode && (
                    <div className="mb-1.5 flex shrink-0 items-center justify-between rounded-lg border border-border/80 bg-muted/60 px-2.5 py-1 text-[11px]">
                      <span className="inline-flex items-center gap-1.5 font-medium text-foreground">
                        <GripVertical className="h-3.5 w-3.5 text-muted-foreground" />
                        {TILE_LABELS[tile.id]}
                      </span>
                      <div className="flex items-center gap-1">
                        {tile.heightPx && (
                          <button
                            type="button"
                            onClick={() =>
                              onTilesChange(
                                tiles.map((t) =>
                                  t.id === tile.id ? { ...t, heightPx: undefined } : t,
                                ),
                              )
                            }
                            className="rounded bg-background/80 px-1.5 py-0.5 text-[10px] font-medium text-muted-foreground hover:text-foreground"
                            title="Reset to auto height"
                          >
                            {tile.heightPx}px ×
                          </button>
                        )}
                        <button
                          type="button"
                          onClick={() =>
                            onTilesChange(
                              tiles.map((t) =>
                                t.id === tile.id ? { ...t, span: cycleTileSpan(t.span) } : t,
                              ),
                            )
                          }
                          className="inline-flex items-center gap-1 rounded bg-background/80 px-1.5 py-0.5 text-[10px] font-medium tabular-nums text-foreground hover:bg-background"
                          title="Cycle tile width"
                        >
                          <Columns3 className="h-2.5 w-2.5" />
                          {tile.span}/12
                        </button>
                      </div>
                    </div>
                  )}

                  <div className="min-h-0 flex-1 overflow-hidden">
                    {renderTileContent(tile)}
                  </div>

                  {/* Live dimension readout pill while dragging */}
                  {isThisResizing && (
                    <div className="pointer-events-none absolute right-3 top-3 z-30 rounded-md border border-primary/40 bg-popover/95 px-2 py-0.5 text-[11px] font-semibold tabular-nums text-foreground shadow-md">
                      {tile.span}/12 cols{tile.heightPx ? ` · ${tile.heightPx}px` : ""}
                    </div>
                  )}

                  {/* Right-edge horizontal resize handle */}
                  <div
                    onMouseDown={(e) =>
                      beginResize(e, tile, "x", e.currentTarget.parentElement)
                    }
                    title="Drag right edge to resize width"
                    className={cn(
                      "absolute inset-y-3 -right-1.5 z-20 hidden w-3 cursor-ew-resize items-center justify-center lg:flex",
                      "opacity-0 transition-opacity group-hover/tile:opacity-100",
                      (editMode || isThisResizing) && "opacity-100",
                    )}
                  >
                    <span className="h-8 w-1 rounded-full bg-border transition-colors hover:bg-primary" />
                  </div>

                  {/* Bottom-edge vertical resize handle */}
                  <div
                    onMouseDown={(e) =>
                      beginResize(e, tile, "y", e.currentTarget.parentElement)
                    }
                    onDoubleClick={() =>
                      onTilesChange(
                        tiles.map((t) =>
                          t.id === tile.id ? { ...t, heightPx: undefined } : t,
                        ),
                      )
                    }
                    title="Drag bottom edge to resize height (double-click to auto)"
                    className={cn(
                      "absolute inset-x-4 -bottom-1.5 z-20 hidden h-3 cursor-ns-resize items-center justify-center lg:flex",
                      "opacity-0 transition-opacity group-hover/tile:opacity-100",
                      (editMode || isThisResizing) && "opacity-100",
                    )}
                  >
                    <span className="h-1 w-10 rounded-full bg-border transition-colors hover:bg-primary" />
                  </div>

                  {/* Bottom-right corner diagonal resize grip */}
                  <div
                    onMouseDown={(e) =>
                      beginResize(e, tile, "xy", e.currentTarget.parentElement)
                    }
                    onDoubleClick={() =>
                      onTilesChange(
                        tiles.map((t) =>
                          t.id === tile.id ? { ...t, heightPx: undefined } : t,
                        ),
                      )
                    }
                    title="Drag corner to resize width & height (double-click to reset height)"
                    className={cn(
                      "absolute -bottom-1 -right-1 z-30 hidden h-4 w-4 cursor-nwse-resize items-end justify-end p-0.5 lg:flex",
                      "opacity-0 transition-opacity group-hover/tile:opacity-100",
                      (editMode || isThisResizing) && "opacity-100",
                    )}
                  >
                    <span className="h-2.5 w-2.5 rounded-br-sm border-b-2 border-r-2 border-muted-foreground/70 transition-colors hover:border-primary" />
                  </div>
                </div>
              );
            })}
          </div>
        </TabsContent>

        {/* TEMPERATURE TAB */}
        <TabsContent value="temperature" className="mt-4">
          <div className="theme-card rounded-xl border border-border/80 bg-card p-4">
            <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
              <div>
                <h3 className="text-sm font-medium text-foreground">Temperature History</h3>
                <p className="text-xs text-muted-foreground">
                  Interactive thermal timeline from live refreshes and imported HDS logs. Scroll or drag to zoom.
                </p>
              </div>
              <span className="text-xs text-muted-foreground tabular-nums">
                {samples.length} total sample{samples.length === 1 ? "" : "s"}
              </span>
            </div>
            <TempChart samples={samples} current={disk.temperature} tall />
          </div>
        </TabsContent>

        {/* ATTRIBUTES TAB */}
        <TabsContent value="attributes" className="mt-4">
          <div className="theme-card overflow-x-auto rounded-xl border border-border/80 bg-card">
            <Table className="min-w-[540px]">
              <TableHeader>
                <TableRow className="bg-muted/40 hover:bg-muted/40">
                  <TableHead className="w-14">ID</TableHead>
                  <TableHead>Attribute</TableHead>
                  <TableHead className="text-right">Value</TableHead>
                  <TableHead className="text-right">Worst</TableHead>
                  <TableHead className="text-right">Thresh</TableHead>
                  <TableHead className="text-right">Raw</TableHead>
                  <TableHead>Raw String</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {disk.attributes.map((a) => {
                  const failing = Boolean(a.whenFailed && a.whenFailed !== "-");
                  return (
                    <TableRow
                      key={a.id}
                      className={cn(failing && "bg-red-500/10 hover:bg-red-500/15")}
                    >
                      <TableCell className="font-mono text-xs text-muted-foreground">
                        {a.id}
                      </TableCell>
                      <TableCell className="font-medium">
                        {a.name}
                        {failing && (
                          <Badge
                            variant="outline"
                            className="ml-2 border-red-500/40 text-red-400"
                          >
                            {a.whenFailed}
                          </Badge>
                        )}
                      </TableCell>
                      <TableCell className="text-right font-mono text-xs tabular-nums">
                        {a.value ?? "—"}
                      </TableCell>
                      <TableCell className="text-right font-mono text-xs tabular-nums">
                        {a.worst ?? "—"}
                      </TableCell>
                      <TableCell className="text-right font-mono text-xs tabular-nums">
                        {a.thresh ?? "—"}
                      </TableCell>
                      <TableCell className="text-right font-mono text-xs tabular-nums">
                        {formatNumber(a.rawValue)}
                      </TableCell>
                      <TableCell className="font-mono text-xs text-muted-foreground">
                        {a.rawString}
                      </TableCell>
                    </TableRow>
                  );
                })}
              </TableBody>
            </Table>
          </div>
        </TabsContent>

        {/* NVME TAB */}
        <TabsContent value="nvme" className="mt-4 space-y-4">
          {disk.nvme && (
            <>
              <div className="grid gap-4 sm:grid-cols-3">
                <div className="theme-card rounded-xl border border-border/80 bg-card p-4">
                  <h3 className="text-center text-xs font-medium text-muted-foreground">
                    Temperature
                  </h3>
                  <ThermalGauge temperature={disk.nvme.temperature} />
                </div>
                <div className="theme-card rounded-xl border border-border/80 bg-card p-4">
                  <h3 className="text-center text-xs font-medium text-muted-foreground">
                    Drive Wear
                  </h3>
                  <PercentGauge
                    value={disk.nvme.percentageUsed}
                    label="Wear Used"
                    invertHealth
                  />
                </div>
                <div className="theme-card rounded-xl border border-border/80 bg-card p-4">
                  <h3 className="text-center text-xs font-medium text-muted-foreground">
                    Spare Capacity
                  </h3>
                  <PercentGauge
                    value={disk.nvme.availableSpare}
                    label="Available Spare"
                    invertHealth={false}
                  />
                </div>
              </div>

              <div className="theme-card rounded-xl border border-border/80 bg-card p-4">
                <h3 className="mb-2 text-sm font-medium text-foreground">NVMe Telemetry</h3>
                <div className="grid gap-x-8 sm:grid-cols-2">
                  <div>
                    <SpecRow
                      label="Critical warning"
                      value={disk.nvme.criticalWarning.toString()}
                      highlight={disk.nvme.criticalWarning > 0 ? "danger" : undefined}
                    />
                    <SpecRow
                      label="Media errors"
                      value={formatNumber(disk.nvme.mediaErrors)}
                      highlight={
                        disk.nvme.mediaErrors && disk.nvme.mediaErrors > 0
                          ? "danger"
                          : undefined
                      }
                    />
                    <SpecRow
                      label="Power cycles"
                      value={formatNumber(disk.nvme.powerCycles)}
                    />
                  </div>
                  <div>
                    <SpecRow
                      label="Data written"
                      value={formatNvmeDataUnits(disk.nvme.dataUnitsWritten)}
                    />
                    <SpecRow
                      label="Data read"
                      value={formatNvmeDataUnits(disk.nvme.dataUnitsRead)}
                    />
                    <SpecRow
                      label="Raw units (W / R)"
                      value={`${formatNumber(disk.nvme.dataUnitsWritten)} / ${formatNumber(disk.nvme.dataUnitsRead)}`}
                      mono
                    />
                  </div>
                </div>
              </div>
            </>
          )}
        </TabsContent>

        {/* SELF-TESTS TAB */}
        <TabsContent value="tests" className="mt-4">
          <div className="theme-card rounded-xl border border-border/80 bg-card p-4">
            <h3 className="text-sm font-medium text-foreground">Hardware Self-Tests</h3>
            <p className="mt-1 text-xs text-muted-foreground">
              Self-tests execute directly on the drive controller and are non-destructive. Short
              tests finish in a few minutes; extended tests scan the entire surface and may take
              hours on large HDDs.
            </p>
            <div className="mt-4 flex flex-wrap gap-2">
              <Button
                size="sm"
                variant="outline"
                disabled={testBusy}
                onClick={() => startTest("short")}
              >
                <Play className="h-3.5 w-3.5" />
                Short test
              </Button>
              <Button
                size="sm"
                variant="outline"
                disabled={testBusy}
                onClick={() => startTest("long")}
              >
                <Play className="h-3.5 w-3.5" />
                Extended test
              </Button>
              <Button
                size="sm"
                variant="outline"
                disabled={testBusy}
                onClick={() => startTest("conveyance")}
              >
                <Play className="h-3.5 w-3.5" />
                Conveyance test
              </Button>
              <Button
                size="sm"
                variant="ghost"
                disabled={testBusy}
                onClick={() => startTest("abort")}
                className="text-muted-foreground hover:text-destructive"
              >
                <Square className="h-3.5 w-3.5" />
                Abort running test
              </Button>
            </div>
            {testBusy && (
              <p className="mt-3 text-xs text-muted-foreground">Sending command to drive…</p>
            )}
            {testMsg && (
              <pre className="mt-3 overflow-x-auto rounded-lg border border-border/70 bg-background/80 p-3 font-mono text-xs text-foreground/90">
                {testMsg}
              </pre>
            )}
          </div>
        </TabsContent>
      </Tabs>
    </div>
  );
}

import { useCallback, useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  HardDrive,
  Folder,
  File as FileIcon,
  FolderOpen,
  Trash2,
  Plus,
  X,
  ChevronRight,
  ArrowLeft,
  RefreshCw,
  PieChart,
  LayoutGrid,
  Search,
  Sparkles,
  AlertTriangle,
  Copy,
  Check,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Progress } from "@/components/ui/progress";
import { EChart, type EChartsOption } from "@/components/EChart";
import { formatCapacity } from "@/lib/format";
import { THEME_EVENT } from "@/lib/themes";
import { cn } from "@/lib/utils";

export interface VolumeInfo {
  name: string;
  mountPoint: string;
  fileSystem: string;
  totalBytes: number;
  availableBytes: number;
  usedBytes: number;
  isRemovable: boolean;
}

export interface SpaceNode {
  name: string;
  path: string;
  size: number;
  isDir: boolean;
  fileCount: number;
  children: SpaceNode[];
}

interface LargeFileEntry {
  name: string;
  path: string;
  size: number;
}

interface ScanResult {
  root: SpaceNode;
  largestFiles: LargeFileEntry[];
  elapsedMs: number;
  totalFiles: number;
  totalDirs: number;
  canceled: boolean;
}

interface ScanProgress {
  files: number;
  dirs: number;
  bytes: number;
  currentPath: string;
}

interface CollectorItem {
  name: string;
  path: string;
  size: number;
  isDir: boolean;
}

const RING_PALETTE = [
  "#10b981",
  "#3b82f6",
  "#8b5cf6",
  "#f59e0b",
  "#ec4899",
  "#06b6d4",
  "#f97316",
  "#84cc16",
  "#6366f1",
  "#14b8a6",
  "#ef4444",
  "#a855f7",
];

function useIsDark(): boolean {
  const [dark, setDark] = useState(() =>
    typeof document !== "undefined"
      ? document.documentElement.classList.contains("dark")
      : true,
  );
  useEffect(() => {
    const sync = () => setDark(document.documentElement.classList.contains("dark"));
    window.addEventListener(THEME_EVENT, sync);
    return () => window.removeEventListener(THEME_EVENT, sync);
  }, []);
  return dark;
}

function findNodeByPath(root: SpaceNode, targetPath: string): SpaceNode | null {
  if (root.path === targetPath) return root;
  for (const child of root.children) {
    if (child.path === targetPath) return child;
    if (child.isDir && child.children.length > 0) {
      const found = findNodeByPath(child, targetPath);
      if (found) return found;
    }
  }
  return null;
}

function buildTrail(root: SpaceNode, targetPath: string): SpaceNode[] {
  if (root.path === targetPath) return [root];
  for (const child of root.children) {
    if (child.path === targetPath) return [root, child];
    if (child.isDir && child.children.length > 0) {
      const sub = buildTrail(child, targetPath);
      if (sub.length > 0) return [root, ...sub];
    }
  }
  return [];
}

function prunePathsFromTree(node: SpaceNode, deletedSet: Set<string>): SpaceNode | null {
  if (node.path && deletedSet.has(node.path)) return null;
  if (!node.isDir || node.children.length === 0) return node;
  const nextChildren: SpaceNode[] = [];
  let removedBytes = 0;
  for (const c of node.children) {
    if (c.path && deletedSet.has(c.path)) {
      removedBytes += c.size;
      continue;
    }
    const updated = prunePathsFromTree(c, deletedSet);
    if (updated) {
      removedBytes += Math.max(0, c.size - updated.size);
      nextChildren.push(updated);
    }
  }
  return {
    ...node,
    size: Math.max(0, node.size - removedBytes),
    children: nextChildren,
  };
}

interface ChartDatum {
  name: string;
  value: number;
  path: string;
  isDir: boolean;
  itemStyle?: { color: string };
  children?: ChartDatum[];
}

function toChartData(node: SpaceNode, depth: number, maxDepth: number, colorOffset = 0): ChartDatum[] {
  if (depth >= maxDepth) return [];
  return node.children
    .filter((c) => c.size > 0)
    .slice(0, depth === 0 ? 18 : 10)
    .map((c, idx) => {
      const baseColor = RING_PALETTE[(idx + colorOffset) % RING_PALETTE.length];
      return {
        name: c.name,
        value: c.size,
        path: c.path,
        isDir: c.isDir,
        itemStyle: depth === 0 ? { color: baseColor } : undefined,
        children:
          c.isDir && depth + 1 < maxDepth
            ? toChartData(c, depth + 1, maxDepth, idx + colorOffset)
            : undefined,
      };
    });
}

export function SpaceAnalyzer() {
  const isDark = useIsDark();
  const [volumes, setVolumes] = useState<VolumeInfo[]>([]);
  const [customPath, setCustomPath] = useState("");
  const [scanning, setScanning] = useState(false);
  const [scanTarget, setScanTarget] = useState<string | null>(null);
  const [progress, setProgress] = useState<ScanProgress | null>(null);
  const [result, setResult] = useState<ScanResult | null>(null);
  const [currentPath, setCurrentPath] = useState<string | null>(null);
  const [vizMode, setVizMode] = useState<"sunburst" | "treemap">("sunburst");
  const [listTab, setListTab] = useState<"folder" | "largest">("folder");
  const [collector, setCollector] = useState<CollectorItem[]>([]);
  const [collectorExpanded, setCollectorExpanded] = useState(false);
  const [dragOverCollector, setDragOverCollector] = useState(false);
  const [cleaning, setCleaning] = useState(false);
  const [confirmPermanent, setConfirmPermanent] = useState(false);
  const [confirmSingleDelete, setConfirmSingleDelete] = useState<CollectorItem | null>(null);
  const [ctxMenu, setCtxMenu] = useState<{ x: number; y: number; item: CollectorItem } | null>(null);
  const [statusMsg, setStatusMsg] = useState<string | null>(null);
  const [copiedPath, setCopiedPath] = useState<string | null>(null);

  useEffect(() => {
    if (!ctxMenu) return;
    const close = () => setCtxMenu(null);
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setCtxMenu(null);
    };
    window.addEventListener("mousedown", close);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("mousedown", close);
      window.removeEventListener("keydown", onKey);
    };
  }, [ctxMenu]);

  const loadVolumes = useCallback(async () => {
    try {
      const list = await invoke<VolumeInfo[]>("list_volumes");
      setVolumes(list);
    } catch {
      // ignore
    }
  }, []);

  useEffect(() => {
    loadVolumes();
    const unlisten = listen<ScanProgress>("space-scan-progress", (e) => {
      setProgress(e.payload);
    });
    return () => {
      unlisten.then((fn) => fn());
    };
  }, [loadVolumes]);

  const startScan = useCallback(async (target: string) => {
    const clean = target.trim();
    if (!clean) return;
    setScanning(true);
    setScanTarget(clean);
    setStatusMsg(null);
    setProgress({ files: 0, dirs: 0, bytes: 0, currentPath: clean });
    try {
      const res = await invoke<ScanResult>("scan_disk_space", { path: clean });
      setResult(res);
      setCurrentPath(res.root.path);
      setListTab("folder");
    } catch (e) {
      setStatusMsg(String(e));
    } finally {
      setScanning(false);
    }
  }, []);

  const cancelScan = useCallback(async () => {
    await invoke("cancel_space_scan").catch(() => {});
  }, []);

  const activeNode = useMemo(() => {
    if (!result) return null;
    if (!currentPath) return result.root;
    return findNodeByPath(result.root, currentPath) ?? result.root;
  }, [result, currentPath]);

  const breadcrumbs = useMemo(() => {
    if (!result || !activeNode) return [];
    const trail = buildTrail(result.root, activeNode.path);
    return trail.length > 0 ? trail : [result.root];
  }, [result, activeNode]);

  const stageItem = useCallback((item: CollectorItem) => {
    if (!item.path) return;
    setCollector((prev) =>
      prev.some((x) => x.path === item.path) ? prev : [...prev, item],
    );
  }, []);

  const unstagePath = useCallback((path: string) => {
    setCollector((prev) => prev.filter((x) => x.path !== path));
  }, []);

  const collectorTotal = useMemo(
    () => collector.reduce((acc, x) => acc + x.size, 0),
    [collector],
  );

  const executeClean = useCallback(
    async (permanent: boolean) => {
      if (collector.length === 0) return;
      setCleaning(true);
      setStatusMsg(null);
      try {
        const paths = collector.map((c) => c.path);
        const cmd = permanent ? "delete_paths_permanent" : "trash_paths";
        const count = await invoke<number>(cmd, { paths });
        const deletedSet = new Set(paths);
        setResult((prev) => {
          if (!prev) return prev;
          const updatedRoot = prunePathsFromTree(prev.root, deletedSet) ?? prev.root;
          return {
            ...prev,
            root: updatedRoot,
            largestFiles: prev.largestFiles.filter((f) => !deletedSet.has(f.path)),
          };
        });
        setCollector([]);
        setConfirmPermanent(false);
        setStatusMsg(
          permanent
            ? `Permanently deleted ${count} item${count === 1 ? "" : "s"} (${formatCapacity(collectorTotal)} freed)`
            : `Moved ${count} item${count === 1 ? "" : "s"} to Recycle Bin / Trash (${formatCapacity(collectorTotal)} freed)`,
        );
        loadVolumes();
      } catch (e) {
        setStatusMsg(String(e));
      } finally {
        setCleaning(false);
      }
    },
    [collector, collectorTotal, loadVolumes],
  );

  const quickTrash = useCallback(
    async (item: CollectorItem) => {
      if (!item.path) return;
      try {
        await invoke<number>("trash_paths", { paths: [item.path] });
        const deletedSet = new Set([item.path]);
        setResult((prev) => {
          if (!prev) return prev;
          const updatedRoot = prunePathsFromTree(prev.root, deletedSet) ?? prev.root;
          return {
            ...prev,
            root: updatedRoot,
            largestFiles: prev.largestFiles.filter((f) => !deletedSet.has(f.path)),
          };
        });
        unstagePath(item.path);
        setStatusMsg(`Moved "${item.name}" to Trash (${formatCapacity(item.size)})`);
        loadVolumes();
      } catch (e) {
        setStatusMsg(String(e));
      }
    },
    [loadVolumes, unstagePath],
  );

  const quickPermanentDelete = useCallback(
    async (item: CollectorItem) => {
      if (!item.path) return;
      setCleaning(true);
      try {
        await invoke<number>("delete_paths_permanent", { paths: [item.path] });
        const deletedSet = new Set([item.path]);
        setResult((prev) => {
          if (!prev) return prev;
          const updatedRoot = prunePathsFromTree(prev.root, deletedSet) ?? prev.root;
          return {
            ...prev,
            root: updatedRoot,
            largestFiles: prev.largestFiles.filter((f) => !deletedSet.has(f.path)),
          };
        });
        unstagePath(item.path);
        setConfirmSingleDelete(null);
        setStatusMsg(`Permanently deleted "${item.name}" (${formatCapacity(item.size)} freed)`);
        loadVolumes();
      } catch (e) {
        setStatusMsg(String(e));
      } finally {
        setCleaning(false);
      }
    },
    [loadVolumes, unstagePath],
  );

  const copyPath = useCallback((path: string) => {
    navigator.clipboard?.writeText(path).catch(() => {});
    setCopiedPath(path);
    setTimeout(() => setCopiedPath((p) => (p === path ? null : p)), 1500);
  }, []);

  const chartOption = useMemo<EChartsOption>(() => {
    if (!activeNode) return {};
    const data = toChartData(activeNode, 0, vizMode === "sunburst" ? 3 : 2);
    const parentSize = Math.max(1, activeNode.size);
    const borderCol = isDark ? "#18181b" : "#ffffff";

    const tooltip = {
      trigger: "item",
      backgroundColor: isDark ? "rgba(18, 18, 22, 0.95)" : "rgba(255, 255, 255, 0.96)",
      borderColor: isDark ? "rgba(255,255,255,0.12)" : "rgba(0,0,0,0.12)",
      borderWidth: 1,
      padding: [10, 12],
      textStyle: { color: isDark ? "#fafafa" : "#18181b", fontSize: 12 },
      formatter: (params: unknown) => {
        const p = params as { name: string; value: number; data?: ChartDatum };
        const pct = ((p.value / parentSize) * 100).toFixed(1);
        const kind = p.data?.isDir ? "Folder" : "File";
        return `
          <div style="font-weight:600;margin-bottom:4px;max-width:260px;overflow:hidden;text-overflow:ellipsis">${p.name}</div>
          <div style="font-size:11px;color:${isDark ? "#a1a1aa" : "#71717a"}">${kind} · ${pct}% of current view</div>
          <div style="margin-top:4px;font-size:13px;font-weight:700;font-variant-numeric:tabular-nums">${formatCapacity(p.value)}</div>
          ${p.data?.isDir && p.data?.path ? `<div style="margin-top:4px;font-size:10px;color:#10b981">Click to drill down</div>` : ""}
        `;
      },
    };

    if (vizMode === "sunburst") {
      return {
        animationDuration: 450,
        tooltip,
        series: [
          {
            type: "sunburst",
            radius: ["22%", "94%"],
            sort: "desc",
            nodeClick: false,
            data,
            itemStyle: {
              borderRadius: 4,
              borderColor: borderCol,
              borderWidth: 1.5,
            },
            label: {
              rotate: "radial",
              minAngle: 14,
              color: "#fafafa",
              fontSize: 11,
              overflow: "truncate",
              width: 72,
            },
            emphasis: {
              focus: "ancestor",
              itemStyle: {
                shadowBlur: 12,
                shadowColor: "rgba(0,0,0,0.35)",
              },
            },
            levels: [
              {},
              { r0: "22%", r: "52%" },
              { r0: "52%", r: "76%", label: { fontSize: 10, minAngle: 18 } },
              { r0: "76%", r: "94%", label: { show: false } },
            ],
          },
        ],
      };
    }

    return {
      animationDuration: 350,
      tooltip,
      series: [
        {
          type: "treemap",
          roam: false,
          nodeClick: false,
          breadcrumb: { show: false },
          left: 4,
          right: 4,
          top: 4,
          bottom: 4,
          data,
          itemStyle: {
            borderColor: borderCol,
            borderWidth: 2,
            gapWidth: 2,
            borderRadius: 6,
          },
          upperLabel: {
            show: true,
            height: 20,
            color: "#fafafa",
            fontSize: 11,
            fontWeight: 600,
          },
          label: {
            show: true,
            formatter: (params: unknown) => {
              const p = params as { name: string; value: number };
              return `${p.name}\n${formatCapacity(p.value)}`;
            },
            color: "#fafafa",
            fontSize: 11,
            lineHeight: 15,
          },
        },
      ],
    };
  }, [activeNode, vizMode, isDark]);

  const handleChartClick = useCallback((params: unknown) => {
    const p = params as { data?: ChartDatum };
    if (p.data?.isDir && p.data?.path) {
      setCurrentPath(p.data.path);
    }
  }, []);

  return (
    <div className="flex h-full w-full flex-col overflow-hidden">
      <div className="min-h-0 flex-1 overflow-y-auto p-5 lg:p-6">
        <div className="w-full space-y-5">
          {/* Top Bar */}
          <div className="flex flex-wrap items-center justify-between gap-3 border-b border-border/70 pb-4">
            <div>
              <h2 className="text-lg font-semibold tracking-tight text-foreground">
                Disk Space Analyzer
              </h2>
              <p className="text-xs text-muted-foreground">
                Parallel Rust filesystem scanner with interactive Sunburst &amp; Treemap visualizations and safe Trash cleanup.
              </p>
            </div>

            <div className="flex flex-wrap items-center gap-2">
              <form
                onSubmit={(e) => {
                  e.preventDefault();
                  startScan(customPath);
                }}
                className="flex items-center gap-1.5"
              >
                <div className="relative">
                  <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground" />
                  <input
                    type="text"
                    value={customPath}
                    onChange={(e) => setCustomPath(e.target.value)}
                    placeholder="Custom folder path (e.g. C:\Users)"
                    className="h-8 w-56 rounded-lg border border-input bg-card/70 pl-8 pr-2.5 text-xs text-foreground placeholder:text-muted-foreground focus:border-ring focus:outline-none sm:w-64"
                  />
                </div>
                <Button size="sm" variant="outline" type="submit" disabled={scanning || !customPath.trim()}>
                  Scan
                </Button>
              </form>

              {result && (
                <Button
                  size="sm"
                  variant="ghost"
                  onClick={() => {
                    setResult(null);
                    setCurrentPath(null);
                  }}
                >
                  <ArrowLeft className="h-3.5 w-3.5" />
                  All Drives
                </Button>
              )}
            </div>
          </div>

          {/* Live Scan Progress Banner */}
          {scanning && (
            <div className="theme-card rounded-xl border border-primary/40 bg-card p-4">
              <div className="flex flex-wrap items-center justify-between gap-3">
                <div className="flex items-center gap-2.5">
                  <RefreshCw className="h-4 w-4 animate-spin text-primary" />
                  <div>
                    <div className="text-sm font-semibold text-foreground">
                      Scanning {scanTarget}…
                    </div>
                    <div className="max-w-xl truncate font-mono text-[11px] text-muted-foreground">
                      {progress?.currentPath || scanTarget}
                    </div>
                  </div>
                </div>
                <div className="flex items-center gap-4">
                  {progress && (
                    <div className="flex items-center gap-3 text-xs tabular-nums text-muted-foreground">
                      <span>
                        <strong className="text-foreground">{progress.files.toLocaleString()}</strong> files
                      </span>
                      <span>
                        <strong className="text-foreground">{progress.dirs.toLocaleString()}</strong> folders
                      </span>
                      <span>
                        <strong className="text-foreground">{formatCapacity(progress.bytes)}</strong>
                      </span>
                    </div>
                  )}
                  <Button size="sm" variant="outline" onClick={cancelScan}>
                    Cancel
                  </Button>
                </div>
              </div>
            </div>
          )}

          {statusMsg && (
            <div className="flex items-center justify-between rounded-xl border border-border/80 bg-card/70 px-3.5 py-2 text-xs text-foreground/90">
              <span>{statusMsg}</span>
              <button
                type="button"
                onClick={() => setStatusMsg(null)}
                className="text-muted-foreground hover:text-foreground"
              >
                <X className="h-3.5 w-3.5" />
              </button>
            </div>
          )}

          {/* VOLUME PICKER VIEW */}
          {!result && !scanning && (
            <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-3">
              {volumes.map((v) => {
                const pct = v.totalBytes > 0 ? (v.usedBytes / v.totalBytes) * 100 : 0;
                return (
                  <div
                    key={v.mountPoint}
                    className="theme-card flex flex-col justify-between rounded-xl border border-border/80 bg-card p-4 transition-colors hover:border-primary/50"
                  >
                    <div>
                      <div className="flex items-start justify-between gap-2">
                        <div className="flex items-center gap-2.5">
                          <div className="flex h-9 w-9 items-center justify-center rounded-lg border border-border/70 bg-muted/40 text-foreground">
                            <HardDrive className="h-4 w-4" />
                          </div>
                          <div>
                            <div className="text-sm font-semibold text-foreground">
                              {v.name} ({v.mountPoint})
                            </div>
                            <div className="text-[11px] text-muted-foreground">
                              {v.fileSystem || "Local Disk"}
                              {v.isRemovable ? " · Removable" : ""}
                            </div>
                          </div>
                        </div>
                        <span className="rounded-md bg-muted/60 px-2 py-0.5 text-xs font-semibold tabular-nums text-foreground">
                          {pct.toFixed(0)}%
                        </span>
                      </div>

                      <div className="mt-4 space-y-1.5">
                        <Progress value={pct} className="h-2" />
                        <div className="flex items-center justify-between text-xs tabular-nums text-muted-foreground">
                          <span>{formatCapacity(v.usedBytes)} used</span>
                          <span>{formatCapacity(v.availableBytes)} free of {formatCapacity(v.totalBytes)}</span>
                        </div>
                      </div>
                    </div>

                    <div className="mt-4 flex items-center gap-2">
                      <Button
                        size="sm"
                        onClick={() => startScan(v.mountPoint)}
                        className="flex-1"
                      >
                        <Sparkles className="h-3.5 w-3.5" />
                        Analyze Space
                      </Button>
                      <Button
                        size="sm"
                        variant="outline"
                        onClick={() =>
                          invoke("reveal_in_explorer", { path: v.mountPoint }).catch(() => {})
                        }
                        title="Open in File Explorer"
                      >
                        <FolderOpen className="h-3.5 w-3.5" />
                      </Button>
                    </div>
                  </div>
                );
              })}
            </div>
          )}

          {/* SCAN RESULTS: SUNBURST / TREEMAP + SYNCHRONIZED EXPLORER */}
          {result && activeNode && (
            <div className="space-y-4">
              {/* Breadcrumbs + View Switcher */}
              <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-border/80 bg-card/70 px-3.5 py-2.5">
                <div className="flex min-w-0 flex-wrap items-center gap-1 text-xs">
                  {breadcrumbs.map((b, i) => {
                    const isLast = i === breadcrumbs.length - 1;
                    return (
                      <div key={b.path || i} className="flex items-center gap-1">
                        {i > 0 && <ChevronRight className="h-3.5 w-3.5 text-muted-foreground/60" />}
                        <button
                          type="button"
                          onClick={() => setCurrentPath(b.path)}
                          className={cn(
                            "max-w-[180px] truncate rounded px-1.5 py-0.5 transition-colors",
                            isLast
                              ? "bg-accent font-semibold text-accent-foreground"
                              : "text-muted-foreground hover:bg-muted hover:text-foreground",
                          )}
                          title={b.path}
                        >
                          {b.name}
                        </button>
                      </div>
                    );
                  })}
                  <span className="ml-2 text-[11px] text-muted-foreground tabular-nums">
                    ({formatCapacity(activeNode.size)} · {activeNode.fileCount.toLocaleString()} files · {(result.elapsedMs / 1000).toFixed(1)}s)
                  </span>
                </div>

                <div className="flex items-center gap-1.5">
                  {activeNode.path && (
                    <>
                      <Button
                        size="sm"
                        variant="ghost"
                        onClick={() => copyPath(activeNode.path)}
                        className="h-8 gap-1 px-2 text-xs text-muted-foreground hover:text-foreground"
                        title={`Copy path: ${activeNode.path}`}
                      >
                        {copiedPath === activeNode.path ? (
                          <Check className="h-3.5 w-3.5 text-emerald-400" />
                        ) : (
                          <Copy className="h-3.5 w-3.5" />
                        )}
                        <span className="hidden md:inline">Copy Path</span>
                      </Button>
                      <Button
                        size="sm"
                        variant="ghost"
                        onClick={() =>
                          invoke("reveal_in_explorer", { path: activeNode.path }).catch(() => {})
                        }
                        className="h-8 w-8 p-0 text-muted-foreground hover:text-foreground"
                        title="Open current folder in Explorer"
                      >
                        <FolderOpen className="h-3.5 w-3.5" />
                      </Button>
                    </>
                  )}
                  <div className="inline-flex items-center rounded-lg border border-border/70 bg-muted/40 p-0.5">
                    <button
                      type="button"
                      onClick={() => setVizMode("sunburst")}
                      className={cn(
                        "inline-flex items-center gap-1.5 rounded-md px-2.5 py-1 text-xs font-medium transition-colors",
                        vizMode === "sunburst"
                          ? "bg-background text-foreground shadow-xs"
                          : "text-muted-foreground hover:text-foreground",
                      )}
                    >
                      <PieChart className="h-3.5 w-3.5" />
                      Sunburst
                    </button>
                    <button
                      type="button"
                      onClick={() => setVizMode("treemap")}
                      className={cn(
                        "inline-flex items-center gap-1.5 rounded-md px-2.5 py-1 text-xs font-medium transition-colors",
                        vizMode === "treemap"
                          ? "bg-background text-foreground shadow-xs"
                          : "text-muted-foreground hover:text-foreground",
                      )}
                    >
                      <LayoutGrid className="h-3.5 w-3.5" />
                      Treemap
                    </button>
                  </div>

                  <Button
                    size="sm"
                    variant="outline"
                    onClick={() => startScan(result.root.path)}
                    disabled={scanning}
                    className="h-8 gap-1.5 text-xs"
                  >
                    <RefreshCw className={cn("h-3.5 w-3.5", scanning && "animate-spin")} />
                    Rescan
                  </Button>
                </div>
              </div>

              {/* Main 12-Col Split: Chart + Ranked List */}
              <div className="grid grid-cols-12 gap-4">
                {/* Interactive Sunburst / Treemap */}
                <div className="theme-card col-span-12 flex flex-col rounded-xl border border-border/80 bg-card p-4 xl:col-span-6">
                  <div className="mb-2 flex items-center justify-between">
                    <div className="text-sm font-medium text-foreground">
                      {vizMode === "sunburst" ? "Radial Sunburst" : "Proportional Treemap"}
                    </div>
                    {breadcrumbs.length > 1 && (
                      <Button
                        size="sm"
                        variant="ghost"
                        onClick={() =>
                          setCurrentPath(breadcrumbs[breadcrumbs.length - 2].path)
                        }
                        className="h-7 gap-1 px-2 text-xs"
                      >
                        <ArrowLeft className="h-3 w-3" />
                        Up one level
                      </Button>
                    )}
                  </div>
                  <div className="relative h-[420px] w-full">
                    <EChart option={chartOption} onClick={handleChartClick} />
                    {vizMode === "sunburst" && (
                      <div className="pointer-events-none absolute inset-0 flex flex-col items-center justify-center text-center">
                        <span className="max-w-[110px] truncate text-xs font-semibold text-foreground">
                          {activeNode.name}
                        </span>
                        <span className="text-sm font-bold tabular-nums text-primary">
                          {formatCapacity(activeNode.size)}
                        </span>
                      </div>
                    )}
                  </div>
                </div>

                {/* Ranked Folder/File Explorer & Largest Files */}
                <div className="theme-card col-span-12 flex flex-col rounded-xl border border-border/80 bg-card p-4 xl:col-span-6">
                  <div className="mb-3 flex items-center justify-between gap-2">
                    <div className="inline-flex items-center rounded-lg border border-border/70 bg-muted/40 p-0.5">
                      <button
                        type="button"
                        onClick={() => setListTab("folder")}
                        className={cn(
                          "rounded-md px-2.5 py-1 text-xs font-medium transition-colors",
                          listTab === "folder"
                            ? "bg-background text-foreground shadow-xs"
                            : "text-muted-foreground hover:text-foreground",
                        )}
                      >
                        Current Folder ({activeNode.children.length})
                      </button>
                      <button
                        type="button"
                        onClick={() => setListTab("largest")}
                        className={cn(
                          "rounded-md px-2.5 py-1 text-xs font-medium transition-colors",
                          listTab === "largest"
                            ? "bg-background text-foreground shadow-xs"
                            : "text-muted-foreground hover:text-foreground",
                        )}
                      >
                        Largest Files ({result.largestFiles.length})
                      </button>
                    </div>
                  </div>

                  <div className="h-[416px] space-y-1.5 overflow-y-auto pr-1">
                    {listTab === "folder"
                      ? activeNode.children.map((item, idx) => {
                          const pct =
                            activeNode.size > 0 ? (item.size / activeNode.size) * 100 : 0;
                          const color = RING_PALETTE[idx % RING_PALETTE.length];
                          const isStaged = collector.some((c) => c.path === item.path);

                          return (
                            <div
                              key={item.path || `${item.name}-${idx}`}
                              draggable={Boolean(item.path)}
                              onDragStart={(e) => {
                                if (!item.path) return;
                                e.dataTransfer.setData(
                                  "application/dinodisk-item",
                                  JSON.stringify({
                                    name: item.name,
                                    path: item.path,
                                    size: item.size,
                                    isDir: item.isDir,
                                  }),
                                );
                                e.dataTransfer.effectAllowed = "copy";
                              }}
                              onContextMenu={(e) => {
                                if (!item.path) return;
                                e.preventDefault();
                                setCtxMenu({
                                  x: e.clientX,
                                  y: e.clientY,
                                  item: {
                                    name: item.name,
                                    path: item.path,
                                    size: item.size,
                                    isDir: item.isDir,
                                  },
                                });
                              }}
                              className="group flex items-center gap-2.5 rounded-lg border border-border/50 bg-background/40 px-2.5 py-2 transition-colors hover:border-border hover:bg-accent/40"
                            >
                              <button
                                type="button"
                                disabled={!item.isDir || !item.path}
                                onClick={() => item.isDir && item.path && setCurrentPath(item.path)}
                                className={cn(
                                  "flex min-w-0 flex-1 items-center gap-2.5 text-left",
                                  item.isDir && item.path && "cursor-pointer",
                                )}
                              >
                                <span
                                  className="h-2.5 w-2.5 shrink-0 rounded-full"
                                  style={{ backgroundColor: color }}
                                />
                                {item.isDir ? (
                                  <Folder className="h-4 w-4 shrink-0 text-amber-400" />
                                ) : (
                                  <FileIcon className="h-4 w-4 shrink-0 text-muted-foreground" />
                                )}
                                <div className="min-w-0 flex-1">
                                  <div className="flex items-center justify-between gap-2">
                                    <span className="truncate text-xs font-medium text-foreground" title={item.path || item.name}>
                                      {item.name}
                                    </span>
                                    <span className="shrink-0 text-xs font-semibold tabular-nums text-foreground">
                                      {formatCapacity(item.size)}
                                    </span>
                                  </div>
                                  <div className="mt-1 flex items-center gap-2">
                                    <div className="h-1.5 flex-1 overflow-hidden rounded-full bg-muted/70">
                                      <div
                                        className="h-full rounded-full"
                                        style={{
                                          width: `${Math.max(1, Math.min(100, pct))}%`,
                                          backgroundColor: color,
                                        }}
                                      />
                                    </div>
                                    <span className="w-10 shrink-0 text-right text-[10px] tabular-nums text-muted-foreground">
                                      {pct.toFixed(1)}%
                                    </span>
                                  </div>
                                </div>
                              </button>

                              {item.path && (
                                <div className="flex shrink-0 items-center gap-0.5 opacity-75 transition-opacity group-hover:opacity-100">
                                  <Button
                                    size="sm"
                                    variant="ghost"
                                    className="h-7 w-7 p-0"
                                    onClick={() => copyPath(item.path)}
                                    title="Copy path"
                                  >
                                    {copiedPath === item.path ? (
                                      <Check className="h-3.5 w-3.5 text-emerald-400" />
                                    ) : (
                                      <Copy className="h-3.5 w-3.5" />
                                    )}
                                  </Button>
                                  <Button
                                    size="sm"
                                    variant="ghost"
                                    className="h-7 w-7 p-0"
                                    onClick={() =>
                                      invoke("reveal_in_explorer", { path: item.path }).catch(() => {})
                                    }
                                    title="Reveal in Explorer"
                                  >
                                    <FolderOpen className="h-3.5 w-3.5" />
                                  </Button>
                                  <Button
                                    size="sm"
                                    variant="ghost"
                                    className={cn(
                                      "h-7 w-7 p-0",
                                      isStaged && "text-primary",
                                    )}
                                    onClick={() =>
                                      isStaged
                                        ? unstagePath(item.path)
                                        : stageItem({
                                            name: item.name,
                                            path: item.path,
                                            size: item.size,
                                            isDir: item.isDir,
                                          })
                                    }
                                    title={isStaged ? "Remove from cleanup collector" : "Add to cleanup collector"}
                                  >
                                    {isStaged ? (
                                      <Check className="h-3.5 w-3.5" />
                                    ) : (
                                      <Plus className="h-3.5 w-3.5" />
                                    )}
                                  </Button>
                                  <Button
                                    size="sm"
                                    variant="ghost"
                                    className="h-7 w-7 p-0 text-muted-foreground hover:text-red-400"
                                    onClick={() =>
                                      quickTrash({
                                        name: item.name,
                                        path: item.path,
                                        size: item.size,
                                        isDir: item.isDir,
                                      })
                                    }
                                    title="Move to Recycle Bin / Trash"
                                  >
                                    <Trash2 className="h-3.5 w-3.5" />
                                  </Button>
                                </div>
                              )}
                            </div>
                          );
                        })
                      : result.largestFiles.map((f) => {
                          const isStaged = collector.some((c) => c.path === f.path);
                          return (
                            <div
                              key={f.path}
                              draggable
                              onDragStart={(e) => {
                                e.dataTransfer.setData(
                                  "application/dinodisk-item",
                                  JSON.stringify({
                                    name: f.name,
                                    path: f.path,
                                    size: f.size,
                                    isDir: false,
                                  }),
                                );
                                e.dataTransfer.effectAllowed = "copy";
                              }}
                              onContextMenu={(e) => {
                                e.preventDefault();
                                setCtxMenu({
                                  x: e.clientX,
                                  y: e.clientY,
                                  item: {
                                    name: f.name,
                                    path: f.path,
                                    size: f.size,
                                    isDir: false,
                                  },
                                });
                              }}
                              className="group flex items-center justify-between gap-2.5 rounded-lg border border-border/50 bg-background/40 px-2.5 py-2 transition-colors hover:border-border hover:bg-accent/40"
                            >
                              <div className="min-w-0 flex-1">
                                <div className="flex items-center justify-between gap-2">
                                  <span className="truncate text-xs font-medium text-foreground" title={f.name}>
                                    {f.name}
                                  </span>
                                  <span className="shrink-0 text-xs font-semibold tabular-nums text-foreground">
                                    {formatCapacity(f.size)}
                                  </span>
                                </div>
                                <div className="truncate font-mono text-[10px] text-muted-foreground" title={f.path}>
                                  {f.path}
                                </div>
                              </div>
                              <div className="flex shrink-0 items-center gap-0.5">
                                <Button
                                  size="sm"
                                  variant="ghost"
                                  className="h-7 w-7 p-0"
                                  onClick={() => copyPath(f.path)}
                                  title="Copy path"
                                >
                                  {copiedPath === f.path ? (
                                    <Check className="h-3.5 w-3.5 text-emerald-400" />
                                  ) : (
                                    <Copy className="h-3.5 w-3.5" />
                                  )}
                                </Button>
                                <Button
                                  size="sm"
                                  variant="ghost"
                                  className="h-7 w-7 p-0"
                                  onClick={() =>
                                    invoke("reveal_in_explorer", { path: f.path }).catch(() => {})
                                  }
                                  title="Reveal in Explorer"
                                >
                                  <FolderOpen className="h-3.5 w-3.5" />
                                </Button>
                                <Button
                                  size="sm"
                                  variant="ghost"
                                  className={cn("h-7 w-7 p-0", isStaged && "text-primary")}
                                  onClick={() =>
                                    isStaged
                                      ? unstagePath(f.path)
                                      : stageItem({
                                          name: f.name,
                                          path: f.path,
                                          size: f.size,
                                          isDir: false,
                                        })
                                  }
                                  title="Add to cleanup collector"
                                >
                                  {isStaged ? (
                                    <Check className="h-3.5 w-3.5" />
                                  ) : (
                                    <Plus className="h-3.5 w-3.5" />
                                  )}
                                </Button>
                              </div>
                            </div>
                          );
                        })}
                  </div>
                </div>
              </div>
            </div>
          )}
        </div>
      </div>

      {/* SAFE CLEANUP COLLECTOR DROPZONE DOCK (SquirrelDisk / DaisyDisk style) */}
      {(result || collector.length > 0) && (
        <div
          onDragOver={(e) => {
            if (e.dataTransfer.types.includes("application/dinodisk-item")) {
              e.preventDefault();
              setDragOverCollector(true);
            }
          }}
          onDragLeave={() => setDragOverCollector(false)}
          onDrop={(e) => {
            e.preventDefault();
            setDragOverCollector(false);
            const raw = e.dataTransfer.getData("application/dinodisk-item");
            if (raw) {
              try {
                const parsed = JSON.parse(raw) as CollectorItem;
                stageItem(parsed);
              } catch {
                // ignore malformed drag payload
              }
            }
          }}
          className={cn(
            "shrink-0 border-t px-5 py-2.5 shadow-lg backdrop-blur transition-colors",
            dragOverCollector
              ? "border-primary bg-primary/15"
              : "border-border bg-card/95",
          )}
        >
          {collector.length === 0 ? (
            <div className="flex items-center justify-between text-xs text-muted-foreground">
              <span className="inline-flex items-center gap-2">
                <Trash2 className="h-3.5 w-3.5 text-muted-foreground/80" />
                <span>
                  <strong className="text-foreground/80">Cleanup Collector:</strong> Drag any folder or file here, right-click for actions, or click <strong className="text-foreground/80">+</strong> to stage for safe removal.
                </span>
              </span>
            </div>
          ) : (
            <div className="space-y-2">
              <div className="flex flex-wrap items-center justify-between gap-3">
                <div className="flex min-w-0 flex-1 flex-wrap items-center gap-2">
                  <button
                    type="button"
                    onClick={() => setCollectorExpanded((v) => !v)}
                    className="inline-flex items-center gap-1.5 rounded-lg bg-primary/15 px-2.5 py-1 text-xs font-semibold text-primary tabular-nums hover:bg-primary/25"
                    title="Click to inspect all staged items"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                    {collector.length} staged · {formatCapacity(collectorTotal)}
                  </button>
                  <div className="flex max-w-xl flex-wrap gap-1">
                    {collector.slice(0, 4).map((c) => (
                      <span
                        key={c.path}
                        className="inline-flex items-center gap-1 rounded-md border border-border/70 bg-background/70 px-2 py-0.5 text-[11px] text-foreground"
                        title={c.path}
                      >
                        <span className="max-w-[120px] truncate">{c.name}</span>
                        <button
                          type="button"
                          onClick={() => unstagePath(c.path)}
                          className="text-muted-foreground hover:text-foreground"
                        >
                          <X className="h-3 w-3" />
                        </button>
                      </span>
                    ))}
                    {collector.length > 4 && (
                      <button
                        type="button"
                        onClick={() => setCollectorExpanded((v) => !v)}
                        className="px-1.5 py-0.5 text-[11px] text-primary hover:underline"
                      >
                        +{collector.length - 4} more
                      </button>
                    )}
                  </div>
                </div>

                <div className="flex items-center gap-2">
                  <Button
                    size="sm"
                    variant="ghost"
                    onClick={() => {
                      setCollector([]);
                      setConfirmPermanent(false);
                      setCollectorExpanded(false);
                    }}
                    disabled={cleaning}
                  >
                    Clear
                  </Button>
                  <Button
                    size="sm"
                    onClick={() => executeClean(false)}
                    disabled={cleaning}
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                    Move to Trash
                  </Button>
                  {!confirmPermanent ? (
                    <Button
                      size="sm"
                      variant="outline"
                      onClick={() => setConfirmPermanent(true)}
                      disabled={cleaning}
                      className="border-red-500/40 text-red-400 hover:bg-red-500/10"
                    >
                      Permanent Delete
                    </Button>
                  ) : (
                    <Button
                      size="sm"
                      variant="destructive"
                      onClick={() => executeClean(true)}
                      disabled={cleaning}
                    >
                      <AlertTriangle className="h-3.5 w-3.5" />
                      Confirm Permanent Delete
                    </Button>
                  )}
                </div>
              </div>

              {collectorExpanded && (
                <div className="max-h-36 space-y-1 overflow-y-auto rounded-lg border border-border/70 bg-background/60 p-2">
                  {collector.map((c) => (
                    <div
                      key={c.path}
                      className="flex items-center justify-between gap-2 rounded px-2 py-1 text-xs hover:bg-accent/40"
                    >
                      <div className="min-w-0 flex-1">
                        <span className="font-medium text-foreground">{c.name}</span>
                        <span className="ml-2 truncate font-mono text-[10px] text-muted-foreground">
                          {c.path}
                        </span>
                      </div>
                      <span className="shrink-0 font-mono text-[11px] tabular-nums text-muted-foreground">
                        {formatCapacity(c.size)}
                      </span>
                      <button
                        type="button"
                        onClick={() => unstagePath(c.path)}
                        className="text-muted-foreground hover:text-foreground"
                      >
                        <X className="h-3.5 w-3.5" />
                      </button>
                    </div>
                  ))}
                </div>
              )}
            </div>
          )}
        </div>
      )}

      {/* Right-click Context Menu for Folder/File Management */}
      {ctxMenu && (
        <div
          style={{
            left: Math.min(ctxMenu.x, window.innerWidth - 220),
            top: Math.min(ctxMenu.y, window.innerHeight - 240),
          }}
          onMouseDown={(e) => e.stopPropagation()}
          className="fixed z-50 w-52 rounded-xl border border-border bg-popover p-1.5 text-xs text-popover-foreground shadow-2xl"
        >
          <div className="truncate border-b border-border/60 px-2 py-1.5 font-semibold text-foreground">
            {ctxMenu.item.name}
          </div>
          <div className="mt-1 space-y-0.5">
            {ctxMenu.item.isDir && (
              <button
                type="button"
                onClick={() => {
                  setCurrentPath(ctxMenu.item.path);
                  setCtxMenu(null);
                }}
                className="flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left hover:bg-accent"
              >
                <Folder className="h-3.5 w-3.5 text-amber-400" />
                Open Folder
              </button>
            )}
            <button
              type="button"
              onClick={() => {
                copyPath(ctxMenu.item.path);
                setCtxMenu(null);
              }}
              className="flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left hover:bg-accent"
            >
              <Copy className="h-3.5 w-3.5" />
              Copy Full Path
            </button>
            <button
              type="button"
              onClick={() => {
                invoke("reveal_in_explorer", { path: ctxMenu.item.path }).catch(() => {});
                setCtxMenu(null);
              }}
              className="flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left hover:bg-accent"
            >
              <FolderOpen className="h-3.5 w-3.5" />
              Reveal in Explorer
            </button>
            <button
              type="button"
              onClick={() => {
                stageItem(ctxMenu.item);
                setCtxMenu(null);
              }}
              className="flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left hover:bg-accent"
            >
              <Plus className="h-3.5 w-3.5 text-primary" />
              Add to Cleanup Collector
            </button>
            <div className="my-1 border-t border-border/60" />
            <button
              type="button"
              onClick={() => {
                quickTrash(ctxMenu.item);
                setCtxMenu(null);
              }}
              className="flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left text-amber-400 hover:bg-amber-500/10"
            >
              <Trash2 className="h-3.5 w-3.5" />
              Move to Trash
            </button>
            <button
              type="button"
              onClick={() => {
                setConfirmSingleDelete(ctxMenu.item);
                setCtxMenu(null);
              }}
              className="flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left text-red-400 hover:bg-red-500/10"
            >
              <AlertTriangle className="h-3.5 w-3.5" />
              Delete Permanently…
            </button>
          </div>
        </div>
      )}

      {/* Permanent Single-Item Delete Confirmation Modal */}
      {confirmSingleDelete && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4 backdrop-blur-[2px]">
          <div className="w-full max-w-md rounded-xl border border-border bg-popover p-5 text-popover-foreground shadow-2xl">
            <div className="flex items-center gap-2.5 text-red-400">
              <AlertTriangle className="h-5 w-5 shrink-0" />
              <h3 className="text-sm font-semibold">Permanently Delete {confirmSingleDelete.isDir ? "Folder" : "File"}?</h3>
            </div>
            <p className="mt-2 text-xs text-muted-foreground">
              This bypasses the Recycle Bin / Trash and cannot be undone.
            </p>
            <div className="mt-3 rounded-lg border border-border/80 bg-background/70 p-2.5">
              <div className="text-xs font-semibold text-foreground">{confirmSingleDelete.name}</div>
              <div className="mt-0.5 break-all font-mono text-[11px] text-muted-foreground">
                {confirmSingleDelete.path}
              </div>
              <div className="mt-1 text-xs font-medium text-red-400 tabular-nums">
                Size: {formatCapacity(confirmSingleDelete.size)}
              </div>
            </div>
            <div className="mt-4 flex justify-end gap-2">
              <Button
                size="sm"
                variant="outline"
                onClick={() => setConfirmSingleDelete(null)}
                disabled={cleaning}
              >
                Cancel
              </Button>
              <Button
                size="sm"
                variant="outline"
                onClick={() => {
                  const target = confirmSingleDelete;
                  setConfirmSingleDelete(null);
                  quickTrash(target);
                }}
                disabled={cleaning}
              >
                Move to Trash Instead
              </Button>
              <Button
                size="sm"
                variant="destructive"
                onClick={() => quickPermanentDelete(confirmSingleDelete)}
                disabled={cleaning}
              >
                Delete Permanently
              </Button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}

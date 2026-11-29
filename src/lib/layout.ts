export type TileId = "kpis" | "temp-chart" | "thermal-gauge" | "specs" | "health";
export type TileSpan = number; // 3..12 in 12-column grid
export type LayoutPresetId = "balanced" | "widescreen" | "thermal" | "compact";

export interface TileConfig {
  id: TileId;
  span: TileSpan;
  heightPx?: number;
}

export interface LayoutPreset {
  id: LayoutPresetId;
  name: string;
  description: string;
  tiles: TileConfig[];
}

export interface LayoutState {
  presetId: LayoutPresetId;
  tiles: TileConfig[];
  sidebarWidth: number;
  sidebarCollapsed: boolean;
  dense: boolean;
}

export const TILE_LABELS: Record<TileId, string> = {
  kpis: "Key Metrics",
  "temp-chart": "Temperature Trend",
  "thermal-gauge": "Thermal Gauge",
  specs: "Drive Specifications",
  health: "Health & Telemetry",
};

export const LAYOUT_PRESETS: LayoutPreset[] = [
  {
    id: "balanced",
    name: "Balanced",
    description: "Classic 2:1 hero chart & gauge",
    tiles: [
      { id: "kpis", span: 12 },
      { id: "temp-chart", span: 8 },
      { id: "thermal-gauge", span: 4 },
      { id: "specs", span: 6 },
      { id: "health", span: 6 },
    ],
  },
  {
    id: "widescreen",
    name: "Widescreen",
    description: "Fullscreen multi-column bento",
    tiles: [
      { id: "kpis", span: 12 },
      { id: "temp-chart", span: 8, heightPx: 380 },
      { id: "thermal-gauge", span: 4, heightPx: 380 },
      { id: "specs", span: 6 },
      { id: "health", span: 6 },
    ],
  },
  {
    id: "thermal",
    name: "Thermal Focus",
    description: "Full-width tall thermal chart",
    tiles: [
      { id: "temp-chart", span: 12, heightPx: 420 },
      { id: "thermal-gauge", span: 4 },
      { id: "kpis", span: 8 },
      { id: "health", span: 6 },
      { id: "specs", span: 6 },
    ],
  },
  {
    id: "compact",
    name: "Compact",
    description: "High-density side-by-side view",
    tiles: [
      { id: "kpis", span: 12 },
      { id: "specs", span: 4 },
      { id: "temp-chart", span: 4, heightPx: 290 },
      { id: "thermal-gauge", span: 4, heightPx: 290 },
      { id: "health", span: 12 },
    ],
  },
];

const STORAGE_KEY = "dinodisk.layout.v2";

export function presetTiles(id: LayoutPresetId): TileConfig[] {
  const found = LAYOUT_PRESETS.find((p) => p.id === id) ?? LAYOUT_PRESETS[0];
  return found.tiles.map((t) => ({ ...t }));
}

export function loadLayoutState(): LayoutState {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) {
      return {
        presetId: "balanced",
        tiles: presetTiles("balanced"),
        sidebarWidth: 320,
        sidebarCollapsed: false,
        dense: false,
      };
    }
    const parsed = JSON.parse(raw) as Partial<LayoutState>;
    const presetId: LayoutPresetId = LAYOUT_PRESETS.some((p) => p.id === parsed.presetId)
      ? (parsed.presetId as LayoutPresetId)
      : "balanced";
    const tiles =
      Array.isArray(parsed.tiles) && parsed.tiles.length === 5
        ? parsed.tiles
        : presetTiles(presetId);
    const sidebarWidth =
      typeof parsed.sidebarWidth === "number"
        ? Math.max(240, Math.min(480, parsed.sidebarWidth))
        : 320;
    return {
      presetId,
      tiles,
      sidebarWidth,
      sidebarCollapsed: Boolean(parsed.sidebarCollapsed),
      dense: Boolean(parsed.dense),
    };
  } catch {
    return {
      presetId: "balanced",
      tiles: presetTiles("balanced"),
      sidebarWidth: 320,
      sidebarCollapsed: false,
      dense: false,
    };
  }
}

export function saveLayoutState(state: LayoutState): void {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(state));
  } catch {
    // ignore storage errors
  }
}

export function reorderTiles(tiles: TileConfig[], fromId: TileId, toId: TileId): TileConfig[] {
  if (fromId === toId) return tiles;
  const fromIdx = tiles.findIndex((t) => t.id === fromId);
  const toIdx = tiles.findIndex((t) => t.id === toId);
  if (fromIdx === -1 || toIdx === -1) return tiles;
  const next = [...tiles];
  const [moved] = next.splice(fromIdx, 1);
  next.splice(toIdx, 0, moved);
  return next;
}

export function clampSpan(span: number): number {
  return Math.max(3, Math.min(12, Math.round(span)));
}

export function clampHeight(px: number): number {
  return Math.max(150, Math.min(720, Math.round(px)));
}

export function cycleTileSpan(span: TileSpan): TileSpan {
  const order = [4, 6, 8, 12];
  const next = order.find((v) => v > span);
  return next ?? order[0];
}

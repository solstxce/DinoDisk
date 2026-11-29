export type TileId = "kpis" | "temp-chart" | "thermal-gauge" | "specs" | "health";
export type TileSpan = 4 | 6 | 8 | 12;
export type LayoutPresetId = "balanced" | "widescreen" | "thermal" | "compact";

export interface TileConfig {
  id: TileId;
  span: TileSpan;
  tall?: boolean;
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
      { id: "temp-chart", span: 6, tall: true },
      { id: "thermal-gauge", span: 3 as unknown as TileSpan }, // normalized below
      { id: "specs", span: 6 },
      { id: "health", span: 6 },
    ],
  },
  {
    id: "thermal",
    name: "Thermal Focus",
    description: "Full-width tall thermal chart",
    tiles: [
      { id: "temp-chart", span: 12, tall: true },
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
      { id: "temp-chart", span: 4 },
      { id: "thermal-gauge", span: 4 },
      { id: "health", span: 12 },
    ],
  },
];

// Clean 12-col definition for Widescreen (4-col gauge + 8-col tall chart, then 6+6 specs/health)
LAYOUT_PRESETS[1].tiles = [
  { id: "kpis", span: 12 },
  { id: "temp-chart", span: 8, tall: true },
  { id: "thermal-gauge", span: 4, tall: true },
  { id: "specs", span: 6 },
  { id: "health", span: 6 },
];

const STORAGE_KEY = "dinodisk.layout.v1";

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

export function cycleTileSpan(span: TileSpan): TileSpan {
  const order: TileSpan[] = [4, 6, 8, 12];
  const idx = order.indexOf(span);
  return order[(idx + 1) % order.length];
}

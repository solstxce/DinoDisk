import type { DiskInfo } from "@/types";

export interface TempSample {
  t: number;
  temp: number;
  max?: number;
}

const KEY = "dinodisk.history.v1";
const MAX_AGE_MS = 400 * 24 * 60 * 60 * 1000;
const MAX_POINTS = 20000;

type History = Record<string, TempSample[]>;
const EMPTY_SERIES: TempSample[] = [];
let cachedHistory: History | null = null;

function load(): History {
  if (cachedHistory) return cachedHistory;
  try {
    const raw = localStorage.getItem(KEY);
    if (!raw) {
      cachedHistory = {};
      return cachedHistory;
    }
    const parsed = JSON.parse(raw) as History;
    cachedHistory = typeof parsed === "object" && parsed !== null ? parsed : {};
    return cachedHistory;
  } catch {
    cachedHistory = {};
    return cachedHistory;
  }
}

function save(history: History) {
  cachedHistory = history;
  try {
    localStorage.setItem(KEY, JSON.stringify(history));
  } catch {
    // storage full or unavailable: history stays in-memory only
  }
}

function prune(samples: TempSample[]): TempSample[] {
  const cutoff = Date.now() - MAX_AGE_MS;
  const kept = samples.filter((s) => s.t >= cutoff);
  return kept.length > MAX_POINTS ? kept.slice(kept.length - MAX_POINTS) : kept;
}

export function recordTemps(disks: DiskInfo[]): History {
  const history = load();
  let dirty = false;
  const next: History = { ...history };
  const now = Date.now();
  for (const disk of disks) {
    if (disk.temperature == null) continue;
    const key = disk.serial || disk.device;
    const samples = next[key] ?? [];
    const last = samples[samples.length - 1];
    const tempChanged = !last || Math.abs(last.temp - disk.temperature) >= 0.3;
    const elapsedEnough = !last || now - last.t >= 5_000;
    if (tempChanged || elapsedEnough) {
      next[key] = prune([...samples, { t: now, temp: disk.temperature }]);
      dirty = true;
    }
  }
  if (dirty) {
    save(next);
    return next;
  }
  return history;
}

export function tempSeries(history: History, disk: DiskInfo): TempSample[] {
  const key = disk.serial || disk.device;
  return history[key] ?? EMPTY_SERIES;
}

export interface HdsDaySample {
  serial: string;
  model: string;
  dayMs: number;
  maxTemp: number | null;
  avgTemp: number | null;
  health: number | null;
  powerOnSeconds: number | null;
}

export function mergeHdsHistory(
  history: History,
  samples: HdsDaySample[],
): { history: History; imported: number } {
  const merged: History = { ...history };
  let imported = 0;
  for (const s of samples) {
    if (s.avgTemp == null) continue;
    const key = s.serial;
    const list = merged[key] ?? [];
    const point = { t: s.dayMs, temp: s.avgTemp, max: s.maxTemp ?? undefined };
    const existing = list.find((x) => Math.abs(x.t - point.t) < 43_200_000);
    if (existing) {
      if (existing.max == null) existing.max = point.max;
      continue;
    }
    list.push(point);
    imported++;
  }
  for (const key of Object.keys(merged)) {
    const list = merged[key].sort((a, b) => a.t - b.t);
    merged[key] = prune(list);
  }
  save(merged);
  return { history: merged, imported };
}

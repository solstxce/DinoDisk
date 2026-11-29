import { TWEAKCN_PRESETS } from "@/lib/tweakcn-data";

export type ThemeMode = "dark" | "light";

export interface ThemePreset {
  id: string;
  name: string;
  fontLabel: string;
  swatches: [string, string, string];
  light: Record<string, string>;
  dark: Record<string, string>;
}

const SYSTEM_FONTS = new Set([
  "sans-serif",
  "serif",
  "monospace",
  "ui-sans-serif",
  "ui-serif",
  "ui-monospace",
  "system-ui",
  "arial",
  "helvetica",
  "georgia",
  "times new roman",
  "courier new",
  "menlo",
  "signifier",
]);

const loadedGoogleFonts = new Set<string>();

function extractPrimaryFont(fontStack?: string): string | null {
  if (!fontStack) return null;
  const first = fontStack.split(",")[0]?.replace(/["']/g, "").trim();
  return first || null;
}

function ensureGoogleFontsLoaded(styles: Record<string, string>): void {
  if (typeof document === "undefined") return;
  const toLoad: string[] = [];

  for (const key of ["font-sans", "font-serif", "font-mono"]) {
    const family = extractPrimaryFont(styles[key]);
    if (!family) continue;
    const lower = family.toLowerCase();
    if (SYSTEM_FONTS.has(lower) || loadedGoogleFonts.has(lower)) continue;
    loadedGoogleFonts.add(lower);
    toLoad.push(family);
  }

  if (toLoad.length === 0) return;

  const families = toLoad
    .map((f) => `family=${encodeURIComponent(f).replace(/%20/g, "+")}:wght@400;500;600;700`)
    .join("&");

  const link = document.createElement("link");
  link.rel = "stylesheet";
  link.href = `https://fonts.googleapis.com/css2?${families}&display=swap`;
  document.head.appendChild(link);
}

export const THEME_PRESETS: ThemePreset[] = TWEAKCN_PRESETS.map((p) => {
  const font = extractPrimaryFont(p.styles.dark["font-sans"] || p.styles.light["font-sans"]) || "Inter";
  const radius = p.styles.dark.radius || p.styles.light.radius || "0.5rem";
  return {
    id: p.id,
    name: p.name,
    fontLabel: `${font} · ${radius}`,
    swatches: p.swatches,
    light: p.styles.light,
    dark: p.styles.dark,
  };
});

const PRESET_KEY = "dinodisk.theme.preset";
const MODE_KEY = "dinodisk.theme.mode";
export const THEME_EVENT = "dinodisk-theme-change";

// All CSS custom properties that any TweakCN preset can set, so switching resets stale values cleanly
const RESETTABLE_PROPS = [
  "background",
  "foreground",
  "card",
  "card-foreground",
  "popover",
  "popover-foreground",
  "primary",
  "primary-foreground",
  "secondary",
  "secondary-foreground",
  "muted",
  "muted-foreground",
  "accent",
  "accent-foreground",
  "destructive",
  "destructive-foreground",
  "border",
  "input",
  "ring",
  "chart-1",
  "chart-2",
  "chart-3",
  "chart-4",
  "chart-5",
  "sidebar",
  "sidebar-foreground",
  "sidebar-primary",
  "sidebar-primary-foreground",
  "sidebar-accent",
  "sidebar-accent-foreground",
  "sidebar-border",
  "sidebar-ring",
  "font-sans",
  "font-serif",
  "font-mono",
  "radius",
  "letter-spacing",
  "shadow-color",
  "shadow-opacity",
  "shadow-blur",
  "shadow-spread",
  "shadow-offset-x",
  "shadow-offset-y",
];

export function loadSavedTheme(): { presetId: string; mode: ThemeMode } {
  try {
    const presetId = localStorage.getItem(PRESET_KEY) || "modern-minimal";
    const mode = (localStorage.getItem(MODE_KEY) as ThemeMode) || "dark";
    const validPreset = THEME_PRESETS.some((p) => p.id === presetId)
      ? presetId
      : THEME_PRESETS[0]?.id || "modern-minimal";
    const validMode: ThemeMode = mode === "light" ? "light" : "dark";
    return { presetId: validPreset, mode: validMode };
  } catch {
    return { presetId: "modern-minimal", mode: "dark" };
  }
}

export function applyTheme(presetId: string, mode: ThemeMode): void {
  const preset =
    THEME_PRESETS.find((p) => p.id === presetId) ?? THEME_PRESETS[0];
  const tokens = preset[mode];
  const root = document.documentElement;

  root.classList.toggle("dark", mode === "dark");
  root.dataset.theme = preset.id;

  // Reset optional style props before applying new theme so shadows/spacing/fonts never bleed across presets
  for (const prop of RESETTABLE_PROPS) {
    root.style.removeProperty(`--${prop}`);
  }

  for (const [key, value] of Object.entries(tokens)) {
    if (value != null && value !== "") {
      root.style.setProperty(`--${key}`, value);
    }
  }

  ensureGoogleFontsLoaded(tokens);

  try {
    localStorage.setItem(PRESET_KEY, preset.id);
    localStorage.setItem(MODE_KEY, mode);
  } catch {
    // ignore storage errors
  }

  window.dispatchEvent(
    new CustomEvent(THEME_EVENT, { detail: { presetId: preset.id, mode } }),
  );
}

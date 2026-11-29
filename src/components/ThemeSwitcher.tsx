import { useEffect, useMemo, useRef, useState } from "react";
import { Check, Moon, Palette, Search, Sun } from "lucide-react";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import {
  THEME_PRESETS,
  applyTheme,
  loadSavedTheme,
  type ThemeMode,
} from "@/lib/themes";

export function ThemeSwitcher() {
  const initial = loadSavedTheme();
  const [presetId, setPresetId] = useState<string>(initial.presetId);
  const [mode, setMode] = useState<ThemeMode>(initial.mode);
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const menuRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    applyTheme(presetId, mode);
  }, [presetId, mode]);

  useEffect(() => {
    if (!open) {
      setQuery("");
      return;
    }
    searchRef.current?.focus();
    const onPointerDown = (e: MouseEvent) => {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
    };
    document.addEventListener("mousedown", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("mousedown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [open]);

  const activePreset =
    THEME_PRESETS.find((p) => p.id === presetId) ?? THEME_PRESETS[0];

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return THEME_PRESETS;
    return THEME_PRESETS.filter(
      (p) =>
        p.name.toLowerCase().includes(q) ||
        p.fontLabel.toLowerCase().includes(q),
    );
  }, [query]);

  return (
    <div className="flex items-center gap-1.5" ref={menuRef}>
      <div className="relative">
        <Button
          size="sm"
          variant="outline"
          onClick={() => setOpen((v) => !v)}
          className="gap-2 px-2.5"
          title="Switch theme preset"
        >
          <Palette className="h-3.5 w-3.5 text-muted-foreground" />
          <span className="hidden max-w-[110px] truncate text-xs sm:inline">
            {activePreset.name}
          </span>
          <span className="flex items-center gap-0.5">
            {activePreset.swatches.slice(0, 2).map((c, idx) => (
              <span
                key={idx}
                className="h-2.5 w-2.5 rounded-full border border-border/80"
                style={{ backgroundColor: c }}
              />
            ))}
          </span>
        </Button>

        {open && (
          <div className="absolute right-0 top-full z-50 mt-2 w-72 rounded-xl border border-border bg-popover p-2 text-popover-foreground shadow-xl">
            <div className="flex items-center justify-between px-1.5 pb-1.5">
              <span className="text-[11px] font-semibold uppercase tracking-wider text-muted-foreground">
                TweakCN Themes ({THEME_PRESETS.length})
              </span>
              <span className="text-[10px] text-muted-foreground">
                {mode === "dark" ? "Dark" : "Light"}
              </span>
            </div>

            <div className="relative mb-2">
              <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-muted-foreground" />
              <input
                ref={searchRef}
                type="text"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder={`Search ${THEME_PRESETS.length} themes…`}
                className="h-8 w-full rounded-lg border border-input bg-background/60 pl-8 pr-2.5 text-xs text-foreground placeholder:text-muted-foreground focus:border-ring focus:outline-none"
              />
            </div>

            <div className="max-h-72 space-y-0.5 overflow-y-auto pr-0.5">
              {filtered.map((preset) => {
                const isSelected = preset.id === presetId;
                return (
                  <button
                    key={preset.id}
                    type="button"
                    onClick={() => {
                      setPresetId(preset.id);
                      setOpen(false);
                    }}
                    className={cn(
                      "flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left transition-colors",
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
              {filtered.length === 0 && (
                <div className="py-6 text-center text-xs text-muted-foreground">
                  No themes matching "{query}"
                </div>
              )}
            </div>
          </div>
        )}
      </div>

      <Button
        size="sm"
        variant="outline"
        onClick={() => setMode((m) => (m === "dark" ? "light" : "dark"))}
        className="w-8 px-0"
        title={mode === "dark" ? "Switch to light mode" : "Switch to dark mode"}
      >
        {mode === "dark" ? (
          <Sun className="h-3.5 w-3.5" />
        ) : (
          <Moon className="h-3.5 w-3.5" />
        )}
      </Button>
    </div>
  );
}

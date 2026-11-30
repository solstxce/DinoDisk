import { useEffect, useMemo, useRef, useState } from "react";
import { Check, Moon, Palette, Search, Sun } from "lucide-react";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import {
  THEME_PRESETS,
  type ThemeMode,
} from "@/lib/themes";

interface ThemeSwitcherProps {
  presetId: string;
  mode: ThemeMode;
  onPresetChange: (id: string) => void;
  onModeChange: (mode: ThemeMode) => void;
}

export function ThemeSwitcher({
  presetId,
  mode,
  onPresetChange,
  onModeChange,
}: ThemeSwitcherProps) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const menuRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (!open) {
      setQuery("");
      return;
    }
    if (window.innerWidth >= 640) {
      searchRef.current?.focus();
    }
    const onPointerDown = (e: PointerEvent) => {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
    };
    const onAndroidBack = (e: Event) => {
      e.preventDefault();
      setOpen(false);
    };
    document.addEventListener("pointerdown", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    window.addEventListener("dinodisk-back-popover", onAndroidBack);
    return () => {
      document.removeEventListener("pointerdown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("dinodisk-back-popover", onAndroidBack);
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
          <>
            <div
              onClick={() => setOpen(false)}
              className="fixed inset-0 z-40 bg-black/40 sm:hidden"
            />
            <div className="fixed inset-x-3 top-[calc(3.75rem+env(safe-area-inset-top))] z-50 flex max-h-[70dvh] flex-col rounded-xl border border-border bg-popover p-2 text-popover-foreground shadow-xl sm:absolute sm:inset-x-auto sm:right-0 sm:top-full sm:mt-2 sm:max-h-none sm:w-72">
              <div className="flex shrink-0 items-center justify-between px-1.5 pb-1.5">
                <span className="text-[11px] font-semibold uppercase tracking-wider text-muted-foreground">
                  TweakCN Themes ({THEME_PRESETS.length})
                </span>
                <span className="text-[10px] text-muted-foreground">
                  {mode === "dark" ? "Dark" : "Light"}
                </span>
              </div>

              <div className="relative mb-2 shrink-0">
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

              <div className="min-h-0 flex-1 space-y-0.5 overflow-y-auto pr-0.5 sm:max-h-72">
                {filtered.map((preset) => {
                  const isSelected = preset.id === presetId;
                  return (
                    <button
                      key={preset.id}
                      type="button"
                      onClick={() => {
                        onPresetChange(preset.id);
                        setOpen(false);
                      }}
                      className={cn(
                        "flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-2 text-left transition-colors sm:py-1.5",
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
          </>
        )}
      </div>

      <Button
        size="sm"
        variant="outline"
        onClick={() => onModeChange(mode === "dark" ? "light" : "dark")}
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

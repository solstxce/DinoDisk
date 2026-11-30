import { useEffect, useMemo, useState } from "react";
import { EChart, echarts, type EChartsOption } from "@/components/EChart";
import type { TempSample } from "@/lib/history";
import { THEME_EVENT } from "@/lib/themes";
import { cn } from "@/lib/utils";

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

export function strokeFor(temp: number | null): string {
  if (temp == null) return "#71717a";
  if (temp >= 55) return "#f87171";
  if (temp >= 45) return "#fbbf24";
  return "#34d399";
}

function areaGradient(color: string, topOpacity = 0.45, midOpacity = 0.16, bottomOpacity = 0.02) {
  return new echarts.graphic.LinearGradient(0, 0, 0, 1, [
    { offset: 0, color: hexWithAlpha(color, topOpacity) },
    { offset: 0.6, color: hexWithAlpha(color, midOpacity) },
    { offset: 1, color: hexWithAlpha(color, bottomOpacity) },
  ]);
}

function hexWithAlpha(hex: string, alpha: number): string {
  const clean = hex.replace("#", "");
  const r = parseInt(clean.slice(0, 2), 16);
  const g = parseInt(clean.slice(2, 4), 16);
  const b = parseInt(clean.slice(4, 6), 16);
  return `rgba(${r}, ${g}, ${b}, ${alpha})`;
}

function fmtAxisTime(ts: number, spanMs: number): string {
  const d = new Date(ts);
  if (spanMs <= 36 * 3600_000) {
    return d.toLocaleTimeString([], {
      hour: "2-digit",
      minute: "2-digit",
      hour12: false,
    });
  }
  return d.toLocaleDateString([], { month: "short", day: "numeric" });
}

function fmtTooltipTime(ts: number, spanMs: number): string {
  const d = new Date(ts);
  if (spanMs <= 36 * 3600_000) {
    return d.toLocaleString([], {
      month: "short",
      day: "numeric",
      hour: "2-digit",
      minute: "2-digit",
    });
  }
  return d.toLocaleString([], {
    year: "numeric",
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

export function TempSparkline({
  samples,
  current,
}: {
  samples: TempSample[];
  current: number | null;
}) {
  const color = strokeFor(current);

  const option = useMemo<EChartsOption>(() => {
    const recent = samples.slice(-48);
    const data = recent.map((s) => [s.t, s.temp]);
    const temps = recent.map((s) => s.temp);
    const min = Math.min(...temps);
    const max = Math.max(...temps);
    const pad = Math.max(1.5, (max - min) * 0.2);

    return {
      animation: false,
      grid: { top: 4, right: 4, bottom: 2, left: 2 },
      xAxis: {
        type: "time",
        show: false,
      },
      yAxis: {
        type: "value",
        show: false,
        min: min - pad,
        max: max + pad,
      },
      series: [
        {
          type: "line",
          data,
          smooth: 0.35,
          showSymbol: false,
          lineStyle: {
            color,
            width: 2,
          },
          areaStyle: {
            origin: "start",
            color: areaGradient(color, 0.4, 0.15, 0.02),
          },
          markPoint:
            data.length > 0
              ? {
                  symbol: "circle",
                  symbolSize: 5,
                  silent: true,
                  label: { show: false },
                  itemStyle: {
                    color,
                    borderColor: "#18181b",
                    borderWidth: 1.5,
                  },
                  data: [{ coord: data[data.length - 1] }],
                }
              : undefined,
        },
      ],
    };
  }, [samples, color]);

  if (samples.length < 2) {
    return (
      <div className="flex h-8 items-center gap-1.5 text-[11px] text-muted-foreground/60">
        <span className="h-1.5 w-1.5 rounded-full bg-muted-foreground/40" />
        <span>Collecting thermal history…</span>
      </div>
    );
  }

  return (
    <div className="h-9 w-full overflow-hidden">
      <EChart option={option} />
    </div>
  );
}

type RangeKey = "24h" | "7d" | "30d" | "all";

const RANGES: { key: RangeKey; label: string; ms: number | null }[] = [
  { key: "24h", label: "24H", ms: 24 * 3600_000 },
  { key: "7d", label: "7D", ms: 7 * 86400_000 },
  { key: "30d", label: "30D", ms: 30 * 86400_000 },
  { key: "all", label: "All", ms: null },
];

export function TempChart({
  samples,
  current,
  compact = false,
  tall = false,
  fillHeight = false,
}: {
  samples: TempSample[];
  current: number | null;
  compact?: boolean;
  tall?: boolean;
  fillHeight?: boolean;
}) {
  const [range, setRange] = useState<RangeKey>("all");
  const isDark = useIsDark();

  const filtered = useMemo(() => {
    const selectedRange = RANGES.find((r) => r.key === range);
    if (!selectedRange?.ms || samples.length === 0) return samples;
    const latest = samples[samples.length - 1].t;
    const cutoff = Math.max(Date.now(), latest) - selectedRange.ms;
    const subset = samples.filter((s) => s.t >= cutoff);
    return subset.length >= 2 ? subset : samples;
  }, [samples, range]);

  const stats = useMemo(() => {
    if (filtered.length === 0) return null;
    let min = Infinity;
    let max = -Infinity;
    let sum = 0;
    for (const s of filtered) {
      if (s.temp < min) min = s.temp;
      const hi = s.max != null ? Math.max(s.temp, s.max) : s.temp;
      if (hi > max) max = hi;
      sum += s.temp;
    }
    return {
      min,
      max,
      avg: sum / filtered.length,
    };
  }, [filtered]);

  const color = strokeFor(current);
  const hasDailyMax = useMemo(
    () => filtered.some((s) => s.max != null),
    [filtered],
  );

  const option = useMemo<EChartsOption>(() => {
    if (filtered.length < 2) return {};

    const spanMs = filtered[filtered.length - 1].t - filtered[0].t;
    const tempData = filtered.map((s) => [s.t, Number(s.temp.toFixed(1))]);
    const maxData = hasDailyMax
      ? filtered
          .filter((s) => s.max != null)
          .map((s) => [s.t, Number((s.max as number).toFixed(1))])
      : [];

    const allVals = [
      ...filtered.map((s) => s.temp),
      ...filtered.filter((s) => s.max != null).map((s) => s.max as number),
    ];
    const minVal = Math.floor(Math.min(...allVals) - 3);
    const maxVal = Math.ceil(Math.max(...allVals) + 3);
    const showZoom = !compact && filtered.length > 24;

    const markLines: Record<string, unknown>[] = [];
    if (maxVal >= 44 && minVal <= 46) {
      markLines.push({
        yAxis: 45,
        name: "Warm",
        lineStyle: { color: "rgba(251, 191, 36, 0.35)", type: "dashed", width: 1 },
        label: {
          show: !compact,
          formatter: "45°C Warm",
          color: "rgba(251, 191, 36, 0.7)",
          fontSize: 10,
          position: "insideEndTop",
        },
      });
    }
    if (maxVal >= 54 && minVal <= 56) {
      markLines.push({
        yAxis: 55,
        name: "Hot",
        lineStyle: { color: "rgba(248, 113, 113, 0.4)", type: "dashed", width: 1 },
        label: {
          show: !compact,
          formatter: "55°C Hot",
          color: "rgba(248, 113, 113, 0.75)",
          fontSize: 10,
          position: "insideEndTop",
        },
      });
    }

    return {
      animationDuration: 350,
      animationEasing: "cubicOut",
      grid: {
        top: hasDailyMax && !compact ? 32 : 16,
        right: 14,
        bottom: showZoom ? 54 : 28,
        left: 38,
      },
      legend:
        hasDailyMax && !compact
          ? {
              top: 0,
              right: 12,
              itemWidth: 14,
              itemHeight: 8,
              textStyle: { color: isDark ? "#a1a1aa" : "#52525b", fontSize: 11 },
            }
          : undefined,
      tooltip: {
        trigger: "axis",
        confine: true,
        backgroundColor: isDark ? "rgba(18, 18, 22, 0.94)" : "rgba(255, 255, 255, 0.96)",
        borderColor: isDark ? "rgba(255, 255, 255, 0.12)" : "rgba(0, 0, 0, 0.12)",
        borderWidth: 1,
        padding: [10, 12],
        textStyle: { color: isDark ? "#fafafa" : "#18181b", fontSize: 12 },
        axisPointer: {
          type: "line",
          lineStyle: {
            color: isDark ? "rgba(255, 255, 255, 0.22)" : "rgba(0, 0, 0, 0.2)",
            width: 1,
            type: "dashed",
          },
        },
        formatter: (params: unknown) => {
          const list = Array.isArray(params) ? params : [params];
          if (list.length === 0) return "";
          const first = list[0] as { value: [number, number] };
          const subCol = isDark ? "#a1a1aa" : "#71717a";
          const rowCol = isDark ? "#d4d4d8" : "#3f3f46";
          const header = `<div style="font-size:11px;color:${subCol};margin-bottom:6px">${fmtTooltipTime(first.value[0], spanMs)}</div>`;
          const rows = list
            .map((p: { seriesName: string; color: string; value: [number, number] }) => {
              return `<div style="display:flex;align-items:center;justify-content:space-between;gap:14px;margin-top:2px">
                <span style="display:inline-flex;align-items:center;gap:6px;color:${rowCol}">
                  <span style="width:7px;height:7px;border-radius:50%;background:${p.color};display:inline-block"></span>
                  ${p.seriesName}
                </span>
                <span style="font-weight:600;font-variant-numeric:tabular-nums">${Number(p.value[1]).toFixed(1)}°C</span>
              </div>`;
            })
            .join("");
          return header + rows;
        },
      },
      xAxis: {
        type: "time",
        boundaryGap: false,
        splitNumber: compact ? 3 : 4,
        axisLine: { lineStyle: { color: isDark ? "rgba(255,255,255,0.08)" : "rgba(0,0,0,0.1)" } },
        axisTick: { show: false },
        axisLabel: {
          color: isDark ? "#71717a" : "#71717a",
          fontSize: 10,
          margin: 10,
          hideOverlap: true,
          alignMinLabel: "left",
          alignMaxLabel: "right",
          formatter: (val: number) => fmtAxisTime(val, spanMs),
        },
        splitLine: { show: false },
      },
      yAxis: {
        type: "value",
        min: minVal,
        max: maxVal,
        axisLine: { show: false },
        axisTick: { show: false },
        axisLabel: {
          color: isDark ? "#71717a" : "#71717a",
          fontSize: 11,
          formatter: "{value}°",
        },
        splitLine: {
          lineStyle: { color: isDark ? "rgba(255,255,255,0.06)" : "rgba(0,0,0,0.07)", type: "dashed" },
        },
      },
      dataZoom: showZoom
        ? [
            { type: "inside", throttle: 50 },
            {
              type: "slider",
              height: 18,
              bottom: 6,
              borderColor: isDark ? "rgba(255,255,255,0.08)" : "rgba(0,0,0,0.1)",
              backgroundColor: isDark ? "rgba(255,255,255,0.03)" : "rgba(0,0,0,0.03)",
              fillerColor: hexWithAlpha(color, 0.16),
              handleStyle: {
                color,
                borderColor: isDark ? "#18181b" : "#ffffff",
              },
              dataBackground: {
                lineStyle: { color: isDark ? "rgba(255,255,255,0.18)" : "rgba(0,0,0,0.18)" },
                areaStyle: { color: isDark ? "rgba(255,255,255,0.05)" : "rgba(0,0,0,0.05)" },
              },
              textStyle: { color: "#71717a", fontSize: 10 },
            },
          ]
        : undefined,
      series: [
        {
          name: "Temperature",
          type: "line",
          data: tempData,
          smooth: 0.3,
          showSymbol: filtered.length <= 16,
          symbol: "circle",
          symbolSize: 5,
          itemStyle: { color },
          lineStyle: {
            color,
            width: 2.5,
            shadowColor: hexWithAlpha(color, 0.35),
            shadowBlur: 10,
            shadowOffsetY: 3,
          },
          areaStyle: {
            origin: "start",
            color: areaGradient(color, 0.48, 0.18, 0.02),
          },
          emphasis: {
            focus: "series",
            itemStyle: {
              borderColor: "#18181b",
              borderWidth: 2,
            },
          },
          markLine:
            markLines.length > 0
              ? {
                  silent: true,
                  symbol: ["none", "none"],
                  data: markLines,
                }
              : undefined,
        },
        ...(hasDailyMax
          ? [
              {
                name: "Daily Max (HDS)",
                type: "line",
                data: maxData,
                smooth: 0.3,
                showSymbol: false,
                connectNulls: true,
                itemStyle: { color: "#a1a1aa" },
                lineStyle: {
                  color: "#a1a1aa",
                  width: 1.5,
                  type: "dashed",
                },
                areaStyle: {
                  origin: "start",
                  color: areaGradient("#a1a1aa", 0.14, 0.04, 0.0),
                },
              },
            ]
          : []),
      ],
    };
  }, [filtered, color, hasDailyMax, compact, isDark]);

  if (samples.length < 2) {
    return (
      <div
        className={cn(
          "flex flex-col items-center justify-center rounded-xl border border-dashed border-border/80 bg-muted/20 text-center",
          compact ? "h-44 px-4" : "h-64 px-6",
        )}
      >
        <p className="text-sm font-medium text-foreground/80">
          Collecting temperature history
        </p>
        <p className="mt-1 max-w-sm text-xs text-muted-foreground">
          Readings are recorded automatically on each refresh, or you can import historical logs via{" "}
          <span className="font-medium text-foreground/80">Import HDS</span>.
        </p>
      </div>
    );
  }

  return (
    <div className={cn("space-y-3", fillHeight && "flex h-full flex-col")}>
      <div className="flex shrink-0 flex-wrap items-center justify-between gap-2">
        {stats && (
          <div className="flex flex-wrap items-center gap-2 text-xs">
            <span className="inline-flex items-center gap-1.5 rounded-md border border-border/70 bg-muted/30 px-2 py-1 tabular-nums">
              <span className="text-muted-foreground">Min</span>
              <span className="font-medium text-foreground">{stats.min.toFixed(1)}°C</span>
            </span>
            <span className="inline-flex items-center gap-1.5 rounded-md border border-border/70 bg-muted/30 px-2 py-1 tabular-nums">
              <span className="text-muted-foreground">Avg</span>
              <span className="font-medium text-foreground">{stats.avg.toFixed(1)}°C</span>
            </span>
            <span className="inline-flex items-center gap-1.5 rounded-md border border-border/70 bg-muted/30 px-2 py-1 tabular-nums">
              <span className="text-muted-foreground">Max</span>
              <span className="font-medium text-foreground">{stats.max.toFixed(1)}°C</span>
            </span>
          </div>
        )}

        <div className="inline-flex items-center rounded-lg border border-border/70 bg-muted/30 p-0.5">
          {RANGES.map((r) => (
            <button
              key={r.key}
              type="button"
              onClick={() => setRange(r.key)}
              className={cn(
                "rounded-md px-2.5 py-1 text-xs font-medium transition-colors",
                range === r.key
                  ? "bg-background text-foreground shadow-xs"
                  : "text-muted-foreground hover:text-foreground",
              )}
            >
              {r.label}
            </button>
          ))}
        </div>
      </div>

      <div
        className={cn(
          "w-full rounded-xl border border-border/70 bg-card/60 p-2",
          fillHeight
            ? "min-h-[160px] flex-1"
            : tall
              ? "h-80"
              : compact
                ? "h-52"
                : "h-72",
        )}
      >
        <EChart option={option} />
      </div>
    </div>
  );
}

export function ThermalGauge({ temperature }: { temperature: number | null }) {
  const color = strokeFor(temperature);
  const val = temperature != null ? Math.round(temperature) : 0;
  const isDark = useIsDark();

  const option = useMemo<EChartsOption>(
    () => ({
      animationDuration: 450,
      series: [
        {
          type: "gauge",
          startAngle: 210,
          endAngle: -30,
          min: 0,
          max: 80,
          radius: "95%",
          center: ["50%", "60%"],
          progress: {
            show: temperature != null,
            roundCap: true,
            width: 10,
            itemStyle: { color },
          },
          axisLine: {
            roundCap: true,
            lineStyle: {
              width: 10,
              color: [[1, isDark ? "rgba(255,255,255,0.08)" : "rgba(0,0,0,0.08)"]],
            },
          },
          pointer: { show: false },
          axisTick: { show: false },
          splitLine: { show: false },
          axisLabel: { show: false },
          title: {
            show: true,
            offsetCenter: [0, "24%"],
            fontSize: 11,
            color: isDark ? "#a1a1aa" : "#71717a",
          },
          detail: {
            valueAnimation: true,
            offsetCenter: [0, "-6%"],
            fontSize: 22,
            fontWeight: 600,
            color: temperature != null ? (isDark ? "#fafafa" : "#18181b") : "#71717a",
            formatter: () => (temperature != null ? `${val}°C` : "—"),
          },
          data: [
            {
              value: val,
              name:
                temperature == null
                  ? "No sensor"
                  : temperature >= 55
                    ? "Hot"
                    : temperature >= 45
                      ? "Warm"
                      : "Optimal",
            },
          ],
        },
      ],
    }),
    [temperature, val, color, isDark],
  );

  return (
    <div className="h-36 w-full">
      <EChart option={option} />
    </div>
  );
}

export function PercentGauge({
  value,
  label,
  invertHealth = false,
}: {
  value: number | null;
  label: string;
  /** When true, lower is healthier (e.g. NVMe wear % used). When false, higher is healthier (e.g. available spare %). */
  invertHealth?: boolean;
}) {
  const pct = value != null ? Math.max(0, Math.min(100, Math.round(value))) : 0;
  const isDark = useIsDark();

  const color = useMemo(() => {
    if (value == null) return "#71717a";
    if (invertHealth) {
      if (pct >= 80) return "#f87171";
      if (pct >= 50) return "#fbbf24";
      return "#34d399";
    }
    if (pct <= 15) return "#f87171";
    if (pct <= 35) return "#fbbf24";
    return "#34d399";
  }, [value, pct, invertHealth]);

  const option = useMemo<EChartsOption>(
    () => ({
      animationDuration: 450,
      series: [
        {
          type: "gauge",
          startAngle: 210,
          endAngle: -30,
          min: 0,
          max: 100,
          radius: "92%",
          center: ["50%", "58%"],
          progress: {
            show: value != null,
            roundCap: true,
            width: 10,
            itemStyle: { color },
          },
          axisLine: {
            roundCap: true,
            lineStyle: {
              width: 10,
              color: [[1, isDark ? "rgba(255,255,255,0.08)" : "rgba(0,0,0,0.08)"]],
            },
          },
          pointer: { show: false },
          axisTick: { show: false },
          splitLine: { show: false },
          axisLabel: { show: false },
          title: {
            show: true,
            offsetCenter: [0, "26%"],
            fontSize: 11,
            color: isDark ? "#a1a1aa" : "#71717a",
          },
          detail: {
            valueAnimation: true,
            offsetCenter: [0, "-6%"],
            fontSize: 22,
            fontWeight: 600,
            color: value != null ? (isDark ? "#fafafa" : "#18181b") : "#71717a",
            formatter: () => (value != null ? `${pct}%` : "—"),
          },
          data: [{ value: pct, name: label }],
        },
      ],
    }),
    [value, pct, color, label, isDark],
  );

  return (
    <div className="h-36 w-full">
      <EChart option={option} />
    </div>
  );
}

import type { DiskInfo } from "@/types";

export function formatCapacity(bytes: number | null): string {
  if (!bytes) return "—";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let v = bytes;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v.toFixed(v >= 100 ? 0 : 1)} ${units[i]}`;
}

export function formatHours(hours: number | null): string {
  if (hours == null) return "—";
  const days = Math.floor(hours / 24);
  const rem = hours % 24;
  if (days > 0) return `${days}d ${rem}h`;
  return `${hours}h`;
}

export function formatNumber(n: number | null): string {
  if (n == null) return "—";
  return n.toLocaleString();
}

export function formatNvmeDataUnits(units: number | null): string {
  if (units == null) return "—";
  // NVMe spec: 1 data unit = 1,000 × 512 bytes = 512,000 bytes
  return formatCapacity(units * 512_000);
}

export function tempClass(temp: number | null): string {
  if (temp == null) return "bg-muted text-muted-foreground";
  if (temp >= 55) return "bg-red-500/15 text-red-400 border-red-500/30";
  if (temp >= 45) return "bg-amber-500/15 text-amber-400 border-amber-500/30";
  return "bg-emerald-500/15 text-emerald-400 border-emerald-500/30";
}

export function statusMeta(disk: DiskInfo): {
  label: string;
  className: string;
} {
  switch (disk.status) {
    case "good":
      return { label: "Healthy", className: "bg-emerald-500/15 text-emerald-400 border-emerald-500/30" };
    case "warning":
      return { label: "Warning", className: "bg-amber-500/15 text-amber-400 border-amber-500/30" };
    case "critical":
      return { label: "Critical", className: "bg-red-500/15 text-red-400 border-red-500/30" };
    default:
      return { label: "Unknown", className: "bg-muted text-muted-foreground" };
  }
}

export function driveTypeLabel(disk: DiskInfo): string {
  if (disk.protocol === "NVMe" || disk.protocol === "USB-NVMe" || disk.nvme) return "NVMe SSD";
  if (disk.isSsd) return "SSD";
  return "HDD";
}

export function keyAttribute(disk: DiskInfo, id: number): number | null {
  const a = disk.attributes.find((x) => x.id === id);
  return a ? (a.rawValue ?? null) : null;
}

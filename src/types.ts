export interface SmartAttribute {
  id: number;
  name: string;
  value: number | null;
  worst: number | null;
  thresh: number | null;
  rawValue: number | null;
  rawString: string;
  whenFailed: string;
}

export interface NvmeHealth {
  criticalWarning: number;
  temperature: number | null;
  percentageUsed: number | null;
  mediaErrors: number | null;
  availableSpare: number | null;
  dataUnitsWritten: number | null;
  dataUnitsRead: number | null;
  powerCycles: number | null;
}

export interface DiskInfo {
  device: string;
  infoName: string;
  devType: string;
  protocol: string;
  model: string;
  family: string;
  serial: string;
  firmware: string;
  capacityBytes: number | null;
  rotationRate: number | null;
  isSsd: boolean;
  temperature: number | null;
  smartPassed: boolean | null;
  powerOnHours: number | null;
  powerCycles: number | null;
  attributes: SmartAttribute[];
  nvme: NvmeHealth | null;
  status: "good" | "warning" | "critical" | "unknown";
  error: string | null;
}

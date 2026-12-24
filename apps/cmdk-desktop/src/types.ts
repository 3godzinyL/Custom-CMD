export type Section = "commands" | "projects" | "agents" | "tools" | "actions";
export type Shell = "cmd" | "powershell";
export type SessionState = "starting" | "prompt" | "running" | "exited";
export type ToolStatus = "FOUND" | "VERIFIED" | "OUTDATED" | "BROKEN" | "NOT_AVAILABLE" | "CONFLICT";

export interface Settings {
  defaultShell: Shell;
  fontSize: number;
  utf8: boolean;
  recordHistory: boolean;
  historyLimit: number;
  scanOnStart: boolean;
  monitor: boolean;
  memoryLimitMb: number;
  reduceMotion: boolean;
  shortcuts: Record<string, string>;
}
export interface SessionInfo {
  id: string; shell: Shell; title: string; cwd: string; state: SessionState; running: string | null; startedAt: number;
}
export interface HistoryEntry {
  id: number; command: string; sensitive: boolean; cwd: string; shell: string; startedAt: number;
  durationMs: number | null; exitCode: number | null; favorite: boolean; runs: number;
}
export interface Project {
  path: string; name: string; isGit: boolean; branch: string | null; stack: string[]; pinned: boolean;
  visits: number; lastOpened: number; lastDir: string; exists: boolean;
}
export interface Install { path: string; source: "PATH" | "REGISTRY" | "KNOWN"; version: string | null; status: ToolStatus; problem: string | null }
export interface ToolReport {
  id: string; name: string; category: string; status: ToolStatus; version: string | null; executable: string | null;
  inPath: boolean; note: string | null; launch: string; installHint: string; installs: Install[];
}
export interface Agent { id: string; name: string; kind: "CLI" | "APP" | "CLOUD"; url: string | null; installHint: string; report: ToolReport | null }
export interface SavedSession { shell: Shell; cwd: string; running: string | null }
export interface Bootstrap {
  version: string; dataDir: string; settings: Settings; sessions: SessionInfo[]; recovery: SavedSession[];
  scanning: boolean; hasPowershell: boolean; windowsBuild: number;
}
export interface PaletteItem { label: string; detail: string; section: Section; complete: string; action: { type: string; [k: string]: string } }
export interface PaletteResult { title: string; items: PaletteItem[]; empty: string }
export interface Opened { id?: string; opened?: boolean; external?: boolean }

export type EngineEvent =
  | { type: "output"; id: string; seq: number; data: string }
  | { type: "state"; id: string; state: SessionState; cwd: string }
  | { type: "exited"; id: string; code: number }
  | { type: "tool"; report: ToolReport }
  | { type: "scan"; running: boolean }
  | { type: "history" } | { type: "projects" } | { type: "sessions" } | { type: "resync" };

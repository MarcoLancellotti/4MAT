import { invoke } from "@tauri-apps/api/core";
import { t } from "./i18n";
import type {
  Diagnostics,
  LibraryOp,
  Media,
  Op,
  Settings,
  Snapshot,
  Spec,
} from "./types";

type Commands = {
  engineSetupStatus: [undefined, import("./EngineSetup").Kit];
  engineSetupInstall: [undefined, void];
  engineSetupImport: [undefined, void];
  engineSetupCancel: [undefined, void];
  engineSetupLicense: [{index:number}, void];
  outputPreview: [{media: Media; spec: Pick<Spec, "kind" | "format" | "profile" | "height" | "language" | "audioTrack">}, OutputPreview];
  namingPreview: [{naming: string; media: {title: string; author: string; source: string}; index: number}, string];
  thumbnail: [{url?: string; itemId?: string; taskId?: string}, string | null];
  interfaceLanguage: [{ language: import("./i18n").LanguageChoice }, void];
  pasteText: [undefined, string];
  snapshot: [undefined, Snapshot];
  analyze: [{ url: string; page: number; token: string }, Media];
  cancelAnalysis: [{ token: string }, void];
  enqueue: [{ spec: Spec; duplicate: "skip" | "copy" }, { skipped: boolean }];
  control: [{ ids: string[]; op: Op }, void];
  openTask: [{ id: string }, void];
  revealTask: [{ id: string }, "missing" | null];
  completionNotice: [{ id: string; title: string; body: string }, void];
  taskbar: [{ value: number | "none" | "busy" }, void];
  settings: [{ settings: Settings }, void];
  chooseDir: [undefined, string | null];
  library: [{ id: string; op: LibraryOp; confirmed?: boolean }, string | null];
  closePreview: [{ token: string }, void];
  diagnostics: [undefined, Diagnostics];
  appUpdateEnabled: [undefined, boolean];
  checkAppUpdate: [undefined, { version: string; notes?: string } | null];
  installAppUpdate: [{ version: string }, void];
  update: [undefined, unknown];
  rollback: [undefined, unknown];
  readLog: [undefined, string[]];
  exportLog: [undefined, unknown];
  close: [{ op: "exit" | "hide" }, void];
};
export interface OutputPreview {
  width: number | null;
  height: number | null;
  size: number | null;
  estimated: boolean;
  conversion: boolean;
}
export function request<K extends keyof Commands>(
  action: K,
  ...args: Commands[K][0] extends undefined ? [] : [Commands[K][0]]
): Promise<Commands[K][1]> {
  const payload = args[0] ?? {};
  const dialogTitle = action === "chooseDir" ? t("Choisir le dossier de destination")
    : action === "exportLog" ? t("Exporter le journal local")
    : action === "library" && "op" in payload && payload.op === "relocate" ? t("Retrouver le média")
    : undefined;
  return invoke("request", { action, payload: dialogTitle ? { ...payload, dialogTitle } : payload });
}
export function errorText(error: unknown) {
  if (typeof error === "string") return error.replace(/^TEMPORAIRE:\s*/, "");
  if (error instanceof Error) return error.message;
  return "L’opération a échoué. Consultez le diagnostic dans les réglages.";
}

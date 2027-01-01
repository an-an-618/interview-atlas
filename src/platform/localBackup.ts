import { invoke, isTauri } from "@tauri-apps/api/core";
import { parseWorkspaceExport } from "../data/workspaceImport";
import type { WorkspaceExport } from "../domain/types";

export const supportsBackup = () =>
  typeof window !== "undefined" && isTauri() && /Windows/i.test(navigator.userAgent);

export async function writeBackup(data: WorkspaceExport, checkpoint = false) {
  if (!supportsBackup()) return;
  const text = JSON.stringify(data);
  parseWorkspaceExport(text);
  await invoke("write_backup", { text, checkpoint });
  window.dispatchEvent(new Event("atlas-backup"));
}

export const listBackups = () => invoke<[string, string[]]>("backup_history");
export const readBackup = (name: string) => invoke<string>("read_backup", { name });
export const chooseFolder = () => invoke<boolean>("choose_backup_folder");

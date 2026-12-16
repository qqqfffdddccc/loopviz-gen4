import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import type { ModFolder } from "@loopviz/engine";

export function listMods(): Promise<ModFolder[]> {
  return invoke<ModFolder[]>("list_mods");
}

export function readModFile(modPath: string, relPath: string): Promise<string> {
  return invoke<string>("read_mod_file", { modPath, relPath });
}

export function modsDir(): Promise<string> {
  return invoke<string>("mods_dir");
}

export async function revealModsDir(): Promise<void> {
  await invoke("reveal_mods_dir");
}

/** Ответ install_mod: мод скопирован или мод с таким id уже есть и копирование ждёт согласия на замену. */
export type InstallOutcome = { status: "installed" | "exists"; id: string; name: string };

export function installMod(source: string, replace: boolean): Promise<InstallOutcome> {
  return invoke<InstallOutcome>("install_mod", { source, replace });
}

/** Диалог выбора папки мода; null, если пользователь закрыл диалог. */
export async function pickModFolder(): Promise<string | null> {
  const picked = await open({ directory: true, multiple: false, title: "Папка мода с manifest.json" });
  return typeof picked === "string" ? picked : null;
}

export function modsAutotestEnabled(): Promise<boolean> {
  return invoke<boolean>("mods_autotest_enabled");
}

export async function modsAutotestLog(message: string): Promise<void> {
  await invoke("mods_autotest_log", { message });
}

export async function modsAutotestExit(code: number): Promise<void> {
  await invoke("mods_autotest_exit", { code });
}

import type { ModLoadResult } from "@loopviz/engine";
import type { SlotKind } from "@loopviz/mod-api";
import type { InstallOutcome } from "./ipc";

/** Чем закончилась попытка добавить мод: этим интерфейс решает, что написать и какую кнопку показать. */
export type InstallReport =
  | { kind: "installed"; name: string; slot: SlotKind }
  | { kind: "exists"; name: string; source: string }
  | { kind: "broken"; name: string; errors: string[] };

export interface InstallDeps {
  install(source: string, replace: boolean): Promise<InstallOutcome>;
  reload(): Promise<void>;
  results(): readonly ModLoadResult[];
  select(slot: SlotKind, moduleId: string): void;
}

/**
 * Копирует мод в папку модов, перезагружает список и сразу выбирает мод в его слоте, чтобы результат был виден
 * в превью. Если мод с таким id уже есть, ничего не копирует и возвращает `exists`: замену подтверждает пользователь.
 */
export async function installAndSelect(source: string, replace: boolean, deps: InstallDeps): Promise<InstallReport> {
  const outcome = await deps.install(source, replace);
  if (outcome.status === "exists") return { kind: "exists", name: outcome.name, source };

  await deps.reload();
  // Мод установлен в папку пользователя под своим id, поэтому и метка ошибки, и id манифеста равны outcome.id.
  const result = deps
    .results()
    .find((r) => r.origin === "user" && (r.status === "ok" ? r.manifest.id : r.label) === outcome.id);
  if (result?.status === "ok") {
    deps.select(result.manifest.slot, result.moduleId);
    return { kind: "installed", name: result.manifest.name, slot: result.manifest.slot };
  }
  return {
    kind: "broken",
    name: outcome.name,
    errors: result?.status === "error" ? result.errors : ["мод скопирован, но не появился в списке после перезагрузки"],
  };
}

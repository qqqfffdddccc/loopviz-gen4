import { maybeRunModsAutotest } from "./autotest";
import { loadMods } from "./loader";
import { maybeRunRefDump } from "./refdump";

/** Первая загрузка модов при старте приложения; в обычном браузере loadMods отметит моды недоступными. */
export function startMods(): void {
  void loadMods();
  void maybeRunModsAutotest();
  void maybeRunRefDump();
}

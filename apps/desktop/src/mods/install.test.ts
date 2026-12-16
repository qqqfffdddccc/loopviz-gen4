import { describe, expect, it, vi } from "vitest";
import type { ModLoadResult } from "@loopviz/engine";
import { installAndSelect, type InstallDeps } from "./install";
import type { InstallOutcome } from "./ipc";

const loaded = (id: string, origin: "user" | "repo" = "user"): ModLoadResult => ({
  status: "ok",
  manifest: { id, name: `Mod ${id}`, slot: "hero", version: "1.0.0", apiVersion: 1, entry: "index.js" },
  path: `/mods/${id}`,
  origin,
  moduleId: `mod.${id}`,
});

function deps(outcome: InstallOutcome, after: ModLoadResult[]): InstallDeps & { selected: [string, string][] } {
  const selected: [string, string][] = [];
  return {
    selected,
    install: vi.fn(async () => outcome),
    reload: vi.fn(async () => undefined),
    results: () => after,
    select: (slot, moduleId) => selected.push([slot, moduleId]),
  };
}

describe("installAndSelect", () => {
  it("после установки перезагружает моды и выбирает новый мод в его слоте", async () => {
    const d = deps({ status: "installed", id: "kick-tunnel", name: "Kick Tunnel" }, [loaded("kick-tunnel")]);
    const report = await installAndSelect("/home/me/kick-tunnel", false, d);
    expect(report).toEqual({ kind: "installed", name: "Mod kick-tunnel", slot: "hero" });
    expect(d.reload).toHaveBeenCalledOnce();
    expect(d.selected).toEqual([["hero", "mod.kick-tunnel"]]);
  });

  it("если мод уже есть, ничего не перезагружает и ждёт согласия на замену", async () => {
    const d = deps({ status: "exists", id: "kick-tunnel", name: "Kick Tunnel" }, []);
    const report = await installAndSelect("/home/me/kick-tunnel", false, d);
    expect(report).toEqual({ kind: "exists", name: "Kick Tunnel", source: "/home/me/kick-tunnel" });
    expect(d.reload).not.toHaveBeenCalled();
    expect(d.selected).toEqual([]);
  });

  it("передаёт согласие на замену в команду установки", async () => {
    const d = deps({ status: "installed", id: "kick-tunnel", name: "Kick Tunnel" }, [loaded("kick-tunnel")]);
    await installAndSelect("/src", true, d);
    expect(d.install).toHaveBeenCalledWith("/src", true);
  });

  it("сломанный мод не выбирается, а ошибки загрузчика уходят в отчёт", async () => {
    const failed: ModLoadResult = {
      status: "error",
      label: "kick-tunnel",
      path: "/mods/kick-tunnel",
      origin: "user",
      errors: ["SyntaxError: Unexpected token"],
    };
    const d = deps({ status: "installed", id: "kick-tunnel", name: "Kick Tunnel" }, [failed]);
    const report = await installAndSelect("/src", false, d);
    expect(report).toEqual({ kind: "broken", name: "Kick Tunnel", errors: ["SyntaxError: Unexpected token"] });
    expect(d.selected).toEqual([]);
  });

  it("одноимённый мод из папки репозитория не путается с установленным", async () => {
    const d = deps({ status: "installed", id: "kick-tunnel", name: "Kick Tunnel" }, [loaded("kick-tunnel", "repo")]);
    const report = await installAndSelect("/src", false, d);
    expect(report.kind).toBe("broken");
    expect(d.selected).toEqual([]);
  });
});

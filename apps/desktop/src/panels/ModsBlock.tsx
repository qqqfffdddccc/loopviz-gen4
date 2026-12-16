import { useEffect, useState } from "react";
import { Section } from "../ui/Section";
import { errorMessage, isTauri } from "../export/ipc";
import { installAndSelect, type InstallDeps, type InstallReport } from "../mods/install";
import { installMod, modsDir, pickModFolder, revealModsDir } from "../mods/ipc";
import { loadMods } from "../mods/loader";
import { useModsStore } from "../mods/mods-store";
import { SLOT_LABELS } from "../state/slots";
import { useAppStore } from "../state/store";
import "../mods/mods.css";

const BROWSER_NOTE = "Моды работают только в приложении LoopViz. В браузере папка модов недоступна.";

const installDeps: InstallDeps = {
  install: installMod,
  reload: loadMods,
  results: () => useModsStore.getState().results,
  select: (slot, moduleId) => useAppStore.getState().setModule(slot, moduleId),
};

function InstallMessage({ report, onReplace, onDismiss }: { report: InstallReport; onReplace(): void; onDismiss(): void }) {
  switch (report.kind) {
    case "installed":
      return (
        <p className="mods-install">
          МОД «{report.name}» ДОБАВЛЕН И ВЫБРАН В СЛОТЕ «{SLOT_LABELS[report.slot]}».
        </p>
      );
    case "exists":
      return (
        <div className="mods-install">
          <p>МОД «{report.name}» УЖЕ УСТАНОВЛЕН. ЗАМЕНИТЬ ЕГО ЭТОЙ ВЕРСИЕЙ?</p>
          <div className="mods-actions">
            <button type="button" className="file-button" onClick={onReplace}>
              [ЗАМЕНИТЬ]
            </button>
            <button type="button" className="file-button" onClick={onDismiss}>
              [ОТМЕНА]
            </button>
          </div>
        </div>
      );
    case "broken":
      return (
        <div className="mods-install">
          <p className="notice">МОД «{report.name}» СКОПИРОВАН, НО НЕ ЗАГРУЗИЛСЯ:</p>
          {report.errors.map((error) => (
            <span key={error} className="mod-error">
              {error}
            </span>
          ))}
        </div>
      );
    default: {
      const unreachable: never = report;
      return unreachable;
    }
  }
}

export function ModsBlock() {
  const status = useModsStore((s) => s.status);
  const results = useModsStore((s) => s.results);
  const listError = useModsStore((s) => s.listError);
  const failures = useModsStore((s) => s.runtimeFailures);
  const [actionError, setActionError] = useState<string | null>(null);
  const [report, setReport] = useState<InstallReport | null>(null);
  const [installing, setInstalling] = useState(false);
  const [folder, setFolder] = useState<string | null>(null);
  const desktop = isTauri();
  const loading = status === "loading";

  useEffect(() => {
    if (!desktop) return;
    let alive = true;
    modsDir()
      .then((dir) => alive && setFolder(dir))
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [desktop]);

  const reveal = async (): Promise<void> => {
    try {
      await revealModsDir();
      setActionError(null);
    } catch (error) {
      setActionError(errorMessage(error));
    }
  };

  const install = async (source: string | null, replace: boolean): Promise<void> => {
    if (!source) return;
    setInstalling(true);
    setActionError(null);
    try {
      setReport(await installAndSelect(source, replace, installDeps));
    } catch (error) {
      setReport(null);
      setActionError(errorMessage(error));
    } finally {
      setInstalling(false);
    }
  };

  const add = async (): Promise<void> => {
    try {
      await install(await pickModFolder(), false);
    } catch (error) {
      setActionError(errorMessage(error));
    }
  };

  return (
    <Section title="МОДЫ" defaultOpen={false}>
      <div className="mods-block">
        {!desktop ? <p className="muted">{BROWSER_NOTE}</p> : null}
        {desktop && status === "ready" && results.length === 0 && !listError ? (
          <p className="muted">МОДОВ НЕТ. НАЖМИТЕ «ДОБАВИТЬ МОД» И ВЫБЕРИТЕ ПАПКУ МОДА.</p>
        ) : null}
        <ul className="mods-list">
          {results.map((result) => {
            if (result.status === "ok") {
              const crash = failures[result.moduleId];
              return (
                <li key={result.moduleId}>
                  [{crash ? "!" : "●"}] {result.manifest.name} v{result.manifest.version} ({result.manifest.slot})
                  {crash ? <span className="mod-error">упал в {crash.stage}: {crash.message}</span> : null}
                </li>
              );
            }
            return (
              <li key={result.path}>
                [ ] {result.label}
                {result.errors.map((error) => (
                  <span key={error} className="mod-error">
                    {error}
                  </span>
                ))}
              </li>
            );
          })}
        </ul>
        {listError ? <p className="notice">{listError}</p> : null}
        {report ? (
          <InstallMessage
            report={report}
            onReplace={() => void install(report.kind === "exists" ? report.source : null, true)}
            onDismiss={() => setReport(null)}
          />
        ) : null}
        {actionError ? <p className="notice">{actionError}</p> : null}
        <div className="mods-actions">
          <button
            type="button"
            className="file-button"
            disabled={!desktop || loading || installing}
            onClick={() => void add()}
          >
            [+] ДОБАВИТЬ МОД
          </button>
          <button type="button" className="file-button" disabled={!desktop || loading} onClick={() => void loadMods()}>
            [↻] ПЕРЕЗАГРУЗИТЬ
          </button>
          <button type="button" className="file-button" disabled={!desktop} onClick={() => void reveal()}>
            [↗] ПАПКА МОДОВ
          </button>
        </div>
        {folder ? <p className="mods-folder muted">ПАПКА: {folder}</p> : null}
      </div>
    </Section>
  );
}

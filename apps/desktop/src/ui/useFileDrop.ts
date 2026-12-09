import { invoke } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { useEffect, useState } from "react";
import { isTauri } from "../export/ipc";

/** Читает перетащенные файлы по путям через Rust: нативный drop Tauri отдаёт только пути. */
async function readDroppedPaths(paths: readonly string[]): Promise<File[]> {
  const files = await Promise.all(
    paths.map(async (path) => {
      const name = path.split(/[\\/]/).pop() ?? path;
      try {
        const bytes = await invoke<ArrayBuffer>("read_dropped_file", { path });
        return new File([bytes], name);
      } catch {
        return null; // неподдерживаемый тип: importFiles сам покажет подсказку, если не останется ничего
      }
    }),
  );
  return files.filter((f): f is File => f !== null);
}

// WebKitGTK (Tauri на Linux) во время dragenter/dragover часто не отдаёт "Files" в types:
// тогда без preventDefault вебвью открывает файл как страницу. Поэтому считаем файлами
// и пустой список типов, и text/uri-list, а сами файлы проверяем уже на drop.
const hasFiles = (event: DragEvent): boolean => {
  const types = event.dataTransfer?.types;
  if (!types || types.length === 0) return true;
  return types.includes("Files") || types.includes("text/uri-list") || types.includes("application/x-moz-file");
};

/** Перетаскивание файлов на всё окно. Возвращает true, пока файл висит над окном. */
export function useFileDrop(onFiles: (files: File[]) => void): boolean {
  const [dragging, setDragging] = useState(false);

  useEffect(() => {
    let depth = 0;
    const enter = (event: DragEvent): void => {
      if (!hasFiles(event)) return;
      event.preventDefault();
      depth += 1;
      setDragging(true);
    };
    const over = (event: DragEvent): void => {
      if (hasFiles(event)) event.preventDefault();
    };
    const leave = (event: DragEvent): void => {
      if (!hasFiles(event)) return;
      depth = Math.max(0, depth - 1);
      if (depth === 0) setDragging(false);
    };
    const drop = (event: DragEvent): void => {
      // Всегда отменяем действие по умолчанию, иначе вебвью уйдёт со страницы на сам файл.
      event.preventDefault();
      depth = 0;
      setDragging(false);
      const files = [...(event.dataTransfer?.files ?? [])];
      if (files.length > 0) onFiles(files);
    };
    window.addEventListener("dragenter", enter);
    window.addEventListener("dragover", over);
    window.addEventListener("dragleave", leave);
    window.addEventListener("drop", drop);
    return () => {
      window.removeEventListener("dragenter", enter);
      window.removeEventListener("dragover", over);
      window.removeEventListener("dragleave", leave);
      window.removeEventListener("drop", drop);
    };
  }, [onFiles]);

  // Нативный drag-and-drop Tauri. Срабатывает там, где он включён (Linux, tauri.linux.conf.json);
  // на macOS dragDropEnabled выключен, событий не будет и работает HTML5-обработчик выше.
  useEffect(() => {
    if (!isTauri()) return;
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void getCurrentWebview()
      .onDragDropEvent((event) => {
        const payload = event.payload;
        if (payload.type === "enter" || payload.type === "over") setDragging(true);
        else if (payload.type === "leave") setDragging(false);
        else if (payload.type === "drop") {
          setDragging(false);
          // Пустой список тоже передаём: importFiles покажет, какие форматы поддерживаются.
          void readDroppedPaths(payload.paths).then(onFiles);
        }
      })
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [onFiles]);

  return dragging;
}

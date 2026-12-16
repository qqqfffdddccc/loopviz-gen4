// Приёмник эталонов из браузера: пишет файлы в папку, печатает лог, завершается по /done.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
const dir = process.argv[2];
const port = Number(process.argv[3] ?? 1430);
mkdirSync(dir, { recursive: true });
const cors = { "Access-Control-Allow-Origin": "*", "Access-Control-Allow-Methods": "POST, OPTIONS", "Access-Control-Allow-Headers": "*" };
const server = Bun.serve({
  hostname: "127.0.0.1",
  port,
  async fetch(req) {
    if (req.method === "OPTIONS") return new Response(null, { headers: cors });
    const url = new URL(req.url);
    if (url.pathname === "/write") {
      const name = url.searchParams.get("name") ?? "";
      if (!/^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/.test(name)) return new Response("bad name", { status: 400, headers: cors });
      writeFileSync(join(dir, name), new Uint8Array(await req.arrayBuffer()));
      return new Response("ok", { headers: cors });
    }
    if (url.pathname === "/log") {
      console.log(`[refdump] ${await req.text()}`);
      return new Response("ok", { headers: cors });
    }
    if (url.pathname === "/done") {
      console.log(`[refdump] done code=${url.searchParams.get("code")}`);
      setTimeout(() => process.exit(0), 100);
      return new Response("ok", { headers: cors });
    }
    return new Response("not found", { status: 404, headers: cors });
  },
});
console.log(`[receiver] http://127.0.0.1:${server.port} -> ${dir}`);

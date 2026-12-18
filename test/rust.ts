import { spawn } from "node:child_process";
import { createServer } from "node:http";
import { once } from "node:events";
import { join } from "node:path";
import { readFileSync, writeFileSync, existsSync } from "node:fs";
import { parse, stringify } from "yaml";
import type { RunOpts } from "./helpers.js";

// Exercise the actual executable with the same route queue and assertions.
export async function runRust(args: string[], home: string, opts: RunOpts) {
  const server = createServer(async (req, res) => {
    try {
      const chunks: Buffer[] = [];
      for await (const chunk of req) chunks.push(chunk);
      const data = Buffer.concat(chunks);
      if (req.url === "/rpc") {
        const { operation, args } = JSON.parse(data.toString());
        const progress: string[] = [];
        const value =
          operation === "sso"
            ? await opts.sso!(args[0], args[1], args[2], (n, s) =>
                progress.push(`[${String(n).padStart(3)}%] ${s}`),
              )
            : await (opts.mail as any)[operation](...args);
        res.end(JSON.stringify({ value, progress }));
        return;
      }
      const headers = new Headers(req.headers as Record<string, string>);
      const body = headers.get("content-type")?.startsWith("multipart/")
        ? await new Response(data, { headers }).formData()
        : data.length
          ? data.toString()
          : undefined;
      const r = await opts.fetch!(
        (req.url?.startsWith("/services/")
          ? "https://hook.dooray.com"
          : "https://api.gov-dooray.com") + req.url,
        { method: req.method, headers, body },
      );
      if (r.headers.has("location")) {
        const u = new URL(r.headers.get("location")!, origin);
        r.headers.set("location", origin + u.pathname + u.search);
      }
      // The process uses a real clock. Throttle after the first concurrent wave.
      if (opts.now && req.url?.startsWith("/common/")) {
        r.headers.set("x-ratelimit-remaining", "0");
        r.headers.set("x-ratelimit-replenish-rate", "0.1");
      }
      res.writeHead(r.status, Object.fromEntries(r.headers));
      res.end(Buffer.from(await r.arrayBuffer()));
    } catch (e) {
      res.writeHead(400);
      res.end(String(e));
    }
  });
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  const origin =
    "http://127.0.0.1:" + (server.address() as { port: number }).port;
  const file = join(home, ".config", "dooray", "config.yaml");
  const original = existsSync(file) ? readFileSync(file, "utf8") : "";
  const network =
    !!opts.fetch ||
    ![
      "auth",
      "mail",
      "doctor",
      "config",
      "cache",
      "completion",
      "__complete",
    ].includes(args[0]!);
  try {
    if (network && original) {
      const cfg = parse(original);
      for (const p of Object.values(cfg.profiles) as any[])
        p.base_url = p.file_url = origin;
      for (const [key, url] of Object.entries(cfg.hooks ?? {}))
        cfg.hooks[key] = origin + new URL(String(url)).pathname;
      writeFileSync(file, stringify(cfg));
    }
    if (args.includes("--env") && network)
      throw Error("preset would bypass loopback");
    const child = spawn(
      opts.tty ? "python3" : process.env.DOORAY_TEST_BIN!,
      opts.tty
        ? ["test/pseudo_terminal.py", process.env.DOORAY_TEST_BIN!, ...args]
        : args,
      {
        env: {
          PATH: process.env.PATH,
          DOORAY_NODE: process.execPath,
          DOORAY_NODE_ADAPTER: join(process.cwd(), "test/adapter.mjs"),
          MOCK_RPC: origin + "/rpc",
          HOME: home,
          USERPROFILE: home,
          XDG_CONFIG_HOME: join(home, ".config"),
          XDG_CACHE_HOME: join(home, ".cache"),
          ...opts.env,
        },
        timeout: 8000,
      },
    );
    let out = "",
      err = "";
    child.stdout.on("data", (v) => (out += v));
    child.stderr.on("data", (v) => (err += v));
    child.stdin.on("error", () => {});
    child.stdin.end(opts.stdin ?? "");
    const [code] = await once(child, "close");
    return {
      code,
      out: out.replaceAll(origin, "https://api.gov-dooray.com"),
      err,
    };
  } finally {
    if (network && original) writeFileSync(file, original);
    server.close();
  }
}

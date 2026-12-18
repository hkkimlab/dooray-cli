import { expect } from "vitest";
import { appendFileSync } from "node:fs";
import { join } from "node:path";
import { createHash } from "node:crypto";
import type { RunResult, FakeFetch } from "./helpers.js";

export async function record(
  args: string[],
  result: RunResult,
  fetch?: typeof globalThis.fetch,
) {
  const dir = process.env.DOORAY_CAPTURE;
  if (!dir) return result;
  const calls = [];
  for (const c of (fetch as FakeFetch)?.calls ?? []) {
    let body = c.body;
    if (body instanceof FormData) {
      const parts = [];
      for (const [k, v] of body)
        parts.push([
          k,
          typeof v === "string"
            ? v
            : [
                v.name,
                createHash("sha256")
                  .update(Buffer.from(await v.arrayBuffer()))
                  .digest("hex"),
              ],
        ]);
      body = parts;
    }
    calls.push({
      method: c.method,
      path: c.url.pathname,
      query: Object.fromEntries(c.url.searchParams),
      body,
      auth: c.headers.has("authorization"),
    });
  }
  const state = expect.getState();
  const file = state.testPath!.split("/").pop()!;
  const record = { test: state.currentTestName, args, ...result, calls };
  appendFileSync(join(dir, file + ".jsonl"), JSON.stringify(record) + "\n");
  return result;
}

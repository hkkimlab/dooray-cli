// Manual read-only checks. Never print response data, identifiers, paths or exception messages.
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createHash } from "node:crypto";
import { isDeepStrictEqual } from "node:util";
const programs = [
  [process.execPath, "dist/bin.js"],
  ...process.argv.slice(2).map((bin) => [bin]),
];
if (programs.length === 1)
  throw Error("pass the release executable and/or installed dooray");
const dir = mkdtempSync(join(tmpdir(), "dooray-read-"));
let passed = 0,
  failed = 0,
  blocked = 0;
const id = (v) => typeof v === "string" && /^\d{15,}$/.test(v);
const list = (rows) => Array.isArray(rows) && rows.every((row) => id(row.id));
const read = (name, args, verify, project = (x) => x) => {
  if (!args) {
    blocked++;
    console.log(name, "blocked");
    return;
  }
  const results = programs.map(([exe, ...prefix], i) => {
    try {
      const r = spawnSync(exe, [...prefix, ...args, "-o", "json", "--quiet"], {
        env: { ...process.env, XDG_CACHE_HOME: join(dir, String(i)) },
        timeout: 45000,
        maxBuffer: 16000000,
      });
      const v = JSON.parse(r.stdout);
      if (r.status !== 0)
        return { status: r.status, api: Number(v.error?.apiCode) || 0 };
      if (!verify(v)) return { status: "shape" };
      return { status: "ok", v, summary: project(v) };
    } catch {
      return { status: "invalid or timeout" };
    }
  });
  const good = results.every(
    (r) =>
      r.status === "ok" && isDeepStrictEqual(r.summary, results[0].summary),
  );
  console.log(
    name,
    good ? "pass" : "fail",
    ...results.map((r) =>
      r.status === "ok" ? "+" : [r.status, r.api ?? ""].join("/"),
    ),
  );
  if (good) passed++;
  else failed++;
  return good ? results[0].v : undefined;
};
try {
  const status = read(
    "auth",
    ["auth", "status"],
    (v) => v.ok === "true" && !!v.name && !!v.env,
  );
  if (status) {
    if (process.env.DOORAY_TEST_MAIL_PROFILE)
      read(
        "mail",
        [
          "mail",
          "list",
          "--size",
          "3",
          "--profile",
          process.env.DOORAY_TEST_MAIL_PROFILE,
        ],
        (v) =>
          Array.isArray(v) &&
          v.every(
            (m) => Number.isInteger(m.uid) && typeof m.seen === "boolean",
          ),
      );
    read(
      "member",
      ["member", "get", "me"],
      (v) => id(v.id) && v.name === status.name,
    );
    const drives = read(
      "drives",
      ["drive", "drives", "--type", "private"],
      (v) => list(v) && v.some((d) => d.type === "private"),
    );
    const d = drives?.find((d) => d.type === "private")?.id;
    const changes = d && ["drive", "changes", "--drive", d, "--size", "5"];
    const page = read(
      "changes",
      changes,
      (v) =>
        Array.isArray(v) &&
        v.length > 0 &&
        v.every(
          (r) => /^\d+$/.test(r.revision) && id(r.file?.id) && r.changeType,
        ),
    );
    const last = page?.at(-1);
    read(
      "follow",
      last && [
        ...changes,
        "--since",
        String(last.revision),
        "--file-id",
        last.file.id,
      ],
      (v) =>
        Array.isArray(v) &&
        v.every(
          (r) =>
            id(r.file?.id) &&
            BigInt(r.revision) >= BigInt(last.revision) &&
            (r.file.id !== last.file.id || r.revision !== last.revision),
        ),
    );
    const files = read(
      "files",
      d && ["drive", "list", "--drive", d, "--limit", "30"],
      list,
    );
    const small = (v) =>
      v.type === "file" && v.size > 0 && v.size <= 1024 * 1024;
    let f = files?.find(small);
    if (!f && files)
      for (const folder of files
        .filter((r) => r.type === "folder")
        .slice(0, 3)) {
        const children = read(
          "folder",
          ["drive", "list", folder.id, "--drive", d, "--limit", "20"],
          list,
        );
        f = children?.find(small);
        if (f) break;
      }
    const meta = read(
      "metadata",
      f && ["drive", "get", f.id, "--drive", d],
      (v) => v.id === f.id && v.size === f.size && v.name === f.name,
    );
    const dest = join(dir, "sample");
    read(
      "download",
      meta && ["drive", "download", meta.id, "--drive", d, "-O", dest],
      (v) => v.fileId === meta.id && readFileSync(dest).length === meta.size,
      () => {
        const hash = createHash("sha256")
          .update(readFileSync(dest))
          .digest("hex");
        rmSync(dest);
        return hash;
      },
    );
    const projects = read(
      "project",
      ["project", "list", "--limit", "3"],
      (v) => list(v) && v.length > 0 && !!v[0].code,
    );
    read(
      "post",
      projects && ["post", "list", projects[0].id, "--limit", "3"],
      list,
    );
    for (const key of [
      "wiki",
      "calendar",
      "reservation resource",
      "messenger channel",
      "contact",
      "stream",
    ]) {
      const extra =
        key === "messenger channel"
          ? ["--name-budget", "0"]
          : key === "stream"
            ? ["--size", "3"]
            : [];
      read(
        key,
        [...key.split(" "), "list", "--limit", "3", ...extra],
        key === "stream"
          ? (v) => Array.isArray(v) && v.every((r) => !!r.type)
          : list,
      );
    }
  }
} finally {
  rmSync(dir, { recursive: true, force: true });
  console.log({ passed, failed, blocked });
  if (failed || blocked) process.exitCode = 1;
}

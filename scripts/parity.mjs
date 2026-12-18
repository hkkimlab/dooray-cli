import { execFileSync } from "node:child_process";
import { join } from "node:path";
import {
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
  mkdirSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { isDeepStrictEqual } from "node:util";
import { program, npm } from "./packages.mjs";

const bin =
  process.argv[2] ??
  join(
    JSON.parse(
      execFileSync("cargo", ["metadata", "--no-deps", "--format-version", "1"]),
    ).target_directory,
    "debug",
    program,
  );
const schema = JSON.parse(readFileSync("crates/dooray-cli/commands.json"));
const coverage = new Map();
let help = 0;
function visit(cmd, path = []) {
  if (!cmd.children.length) coverage.set(path.join(" "), 0);
  if (!cmd.name.startsWith("__")) {
    const out = execFileSync(bin, [...path, "--help"], { encoding: "utf8" });
    if (out !== cmd.help) throw Error("help differs for " + path.join(" "));
    help++;
  }
  for (const sub of cmd.children) visit(sub, [...path, sub.name]);
}
function count(args) {
  let cmd = schema;
  const path = [];
  for (let i = 0; i < args.length; i++) {
    if (args[i].startsWith("-")) {
      if (["--profile", "--format", "-o", "--env", "--limit"].includes(args[i]))
        i++;
      continue;
    }
    const next = cmd.children.find(
      (sub) => sub.name === args[i] || sub.aliases.includes(args[i]),
    );
    if (!next) break;
    path.push(next.name);
    cmd = next;
    if (!cmd.children.length) {
      const key = path.join(" ");
      coverage.set(key, coverage.get(key) + 1);
      return;
    }
  }
}
visit(schema);
const tmp = mkdtempSync(join(tmpdir(), "dooray-parity-"));
let total = 0,
  fail = 0;
function records(dir, file) {
  const data = readFileSync(join(dir, file), "utf8").replaceAll(
    /dooray-test-[a-zA-Z0-9]+/g,
    "dooray-test-TMP",
  );
  return data
    .trim()
    .split("\n")
    .map((line) => {
      const r = JSON.parse(line);
      if (r.args[0] === "messenger") {
        const lookups = r.calls.filter((c) =>
          c.path.startsWith("/common/v1/members/"),
        );
        r.calls = [
          ...r.calls.filter((c) => !lookups.includes(c)),
          ...lookups.sort((a, b) => a.path.localeCompare(b.path)),
        ];
      }
      if (r.args[0] === "calendar" && !r.args.includes("--from"))
        for (const c of r.calls) {
          if (c.query.timeMin) {
            const start = Date.parse(c.query.timeMin);
            if (
              !Number.isFinite(start) ||
              !c.query.timeMin.endsWith("+09:00") ||
              Math.abs(start - Date.now()) > 600000
            )
              throw Error("unexpected default time");
            c.query.timeMax = Date.parse(c.query.timeMax) - start;
            delete c.query.timeMin;
          }
        }
      if (/^[\[{]/.test(r.out))
        try {
          r.out = JSON.parse(r.out);
        } catch {}
      return r;
    });
}
try {
  for (const [label, exe] of [
    ["ts", ""],
    ["rust", bin],
  ]) {
    const dir = join(tmp, label);
    mkdirSync(dir);
    execFileSync(process.execPath, [npm, "test", "--", "test/commands"], {
      stdio: "inherit",
      env: { ...process.env, DOORAY_TEST_BIN: exe, DOORAY_CAPTURE: dir },
    });
  }
  for (const file of readdirSync(join(tmp, "ts"))) {
    const ts = records(join(tmp, "ts"), file),
      rust = records(join(tmp, "rust"), file);
    if (ts.length !== rust.length)
      throw Error("test count differs for " + file);
    for (const [i, r] of ts.entries()) {
      total++;
      count(r.args);
      const v = rust[i];
      if (!isDeepStrictEqual(r, v)) {
        fail++;
        const keys = Object.keys(r).filter(
          (k) => !isDeepStrictEqual(r[k], v[k]),
        );
        console.error(
          r.args.slice(0, 3).join(" "),
          keys.join(","),
          ...keys.map((k) => JSON.stringify([r[k], v[k]]).slice(0, 500)),
        );
      }
    }
  }
  const missing = [...coverage].filter(([, n]) => !n);
  if (missing.length)
    throw Error("No command comparison: " + missing.map(([k]) => k).join(", "));
  console.log({ total, fail, help, commands: coverage.size });
  if (process.argv.includes("--counts"))
    console.log(JSON.stringify(Object.fromEntries(coverage)));
  if (fail) process.exitCode = 1;
} finally {
  rmSync(tmp, { recursive: true, force: true });
}

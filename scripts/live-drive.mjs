// Manual only. The operator must designate a drive for this run. No permanent deletion.
import { spawnSync } from "node:child_process";
import { randomUUID, createHash } from "node:crypto";
import { join } from "node:path";
import { tmpdir } from "node:os";
import {
  mkdtempSync,
  writeFileSync,
  readFileSync,
  existsSync,
  rmSync,
} from "node:fs";

const id = (s) => typeof s === "string" && /^\d{15,}$/.test(s);
const approved = process.env.DOORAY_TEST_DRIVE;
const bin = process.argv[2];
if (!id(approved) || !bin || process.env.CI)
  throw Error(
    "Requires an explicitly designated test drive and executable outside CI",
  );
const dir = mkdtempSync(join(tmpdir(), "dooray-write-"));
const name = "dooray-cli-test-" + randomUUID();
const source = join(dir, "sample.bin"),
  copy = join(dir, "readback"),
  local = join(dir, "mirror");
const digest = (data) => createHash("sha256").update(data).digest("hex");
const owned = [];
let drive,
  root,
  step = "resolve",
  failed = false,
  passed = 0,
  uncertain = false;
function check(ok) {
  if (!ok) throw Error("condition");
}
function pass() {
  console.log(step, "pass");
  passed++;
}
function run(args, ts = false) {
  const r = spawnSync(
    ts ? process.execPath : bin,
    [...(ts ? ["dist/bin.js"] : []), "drive", ...args, "-o", "json", "--quiet"],
    {
      timeout: 90000,
      maxBuffer: 33554432,
      env: { ...process.env, XDG_CACHE_HOME: join(dir, "cache") },
    },
  );
  if (r.status !== 0) {
    console.error("command failed", args[0], r.status);
    throw Error("command");
  }
  return r.stdout.length ? JSON.parse(r.stdout) : null;
}
const cli = (...args) => run([...args, "--drive", drive]);
const list = (parent) => cli("list", parent);
function remember(parent, row, label, folder = false) {
  check(id(row?.id) && row.id !== root && !owned.some((o) => o.id === row.id));
  const entry = { parent, id: row.id, label, folder };
  owned.push(entry);
  uncertain = false;
  confirm(entry);
  return entry;
}
function confirm(entry) {
  const rows = list(entry.parent);
  const row = rows.find((r) => r.id === entry.id);
  check(
    row?.name === entry.label &&
      (row.type === "folder") === entry.folder &&
      row.driveId === drive,
  );
  return row;
}
function create(parent, label) {
  check(!list(parent).some((row) => row.name === label));
  uncertain = true;
  return remember(parent, cli("mkdir", label, "--parent", parent), label, true);
}
try {
  const matches = run(["drives", "--type", "project"]).filter(
    (d) => d.id === approved || d.project?.id === approved,
  );
  check(matches.length === 1 && id(matches[0].id));
  drive = matches[0].id;
  const info = cli("get", "/");
  check(
    info.driveId === drive &&
      info.type === "folder" &&
      info.subType === "root" &&
      id(info.id),
  );
  root = info.id;
  pass();
  step = "mkdir";
  const base = create(root, name);
  const nested = create(base.id, "nested");
  pass();
  step = "upload and metadata";
  const v1 = Buffer.from("dooray-fixture-A"),
    v2 = Buffer.from("dooray-fixture-B"),
    v3 = Buffer.from("dooray-fixture-C");
  writeFileSync(source, v1);
  uncertain = true;
  const file = remember(
    base.id,
    cli("upload", source, "--parent", base.id),
    "sample.bin",
  );
  const meta = cli("get", file.id);
  check(
    meta.id === file.id &&
      meta.size === v1.length &&
      meta.name === file.label &&
      meta.driveId === drive,
  );
  const old = run(["get", file.id, "--drive", drive], true);
  check(old.id === file.id && old.size === meta.size && old.name === meta.name);
  pass();
  function download(bytes) {
    cli("download", file.id, "-O", copy);
    check(digest(readFileSync(copy)) === digest(bytes));
  }
  step = "initial hash";
  download(v1);
  pass();
  step = "same-size update and hash";
  writeFileSync(source, v2);
  confirm(file);
  cli("update", file.id, source);
  download(v2);
  pass();
  step = "rename";
  confirm(file);
  cli("rename", file.id, "renamed.bin");
  file.label = "renamed.bin";
  confirm(file);
  pass();
  step = "move";
  confirm(nested);
  check(list(nested.id).length === 0);
  cli("mv", file.id, nested.id);
  file.parent = nested.id;
  confirm(file);
  check(!list(base.id).some((row) => row.id === file.id));
  pass();
  step = "dry pull";
  check(
    cli("pull", nested.id, local, "--dry-run").downloaded === 1 &&
      !existsSync(local),
  );
  pass();
  step = "pull and size skip";
  const localFile = join(local, file.label);
  check(
    cli("pull", nested.id, local).downloaded === 1 &&
      digest(readFileSync(localFile)) === digest(v2),
  );
  writeFileSync(localFile, v3);
  check(
    cli("pull", nested.id, local).skipped === 1 &&
      digest(readFileSync(localFile)) === digest(v3),
  );
  pass();
  step = "dry push and size skip";
  check(cli("push", local, nested.id).skipped === 1);
  check(cli("push", local, nested.id, "--force", "--dry-run").uploaded === 1);
  download(v2);
  pass();
  step = "force push and hash";
  confirm(file);
  check(list(nested.id).length === 1);
  check(cli("push", local, nested.id, "--force").uploaded === 1);
  download(v3);
  pass();
  step = "force pull and hash";
  writeFileSync(localFile, v1);
  check(
    cli("pull", nested.id, local, "--force").downloaded === 1 &&
      digest(readFileSync(localFile)) === digest(v3),
  );
  pass();
} catch {
  failed = true;
  console.error(step, "failed");
} finally {
  step = "trash and verify";
  try {
    for (const item of [...owned].reverse()) {
      confirm(item);
      if (item.folder) check(list(item.id).length === 0);
      cli("rm", item.id, "--yes");
      check(!list(item.parent).some((row) => row.id === item.id));
    }
    check(!uncertain);
    if (root) check(!list(root).some((row) => row.name === name));
    if (owned.length) pass();
  } catch {
    failed = true;
    // Private recovery journal exists only when cleanup could not be verified.
    writeFileSync(
      join(dir, "recovery.json"),
      JSON.stringify({ name, drive, root, owned }),
      { mode: 0o600 },
    );
    console.error("cleanup unverified, private recovery journal retained");
  }
  if (!existsSync(join(dir, "recovery.json")))
    rmSync(dir, { recursive: true, force: true });
  console.log({ passed, failed });
  if (failed) process.exitCode = 1;
}

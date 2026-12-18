import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { setTimeout as pause } from "node:timers/promises";
import {
  name,
  version,
  platforms,
  integrity,
  tarball,
  runNpm,
  manifest,
} from "./packages.mjs";

function check(pkg, file) {
  const row = pkg?.versions?.[version];
  if (!row) return false;
  assert.equal(row.name, file.name);
  assert.equal(row.version, version);
  assert.equal(
    row.dist.integrity,
    file.integrity,
    "integrity mismatch for " + file.name,
  );
  assert.equal(
    pkg["dist-tags"].latest,
    version,
    "latest differs for " + file.name,
  );
  if (file.name === name)
    assert.deepEqual(row.optionalDependencies, manifest.optionalDependencies);
  return true;
}
export async function release(files, { lookup, publish, pause }) {
  assert.deepEqual(
    files.map((f) => f.name),
    [...platforms.map((p) => name + "-" + p), name],
  );
  for (const file of files) check(await lookup(file.name), file);
  async function verify(file) {
    for (let i = 0; i < 24; i++) {
      if (check(await lookup(file.name), file)) return;
      await pause(5000);
    }
    throw Error(file.name + " unavailable");
  }
  for (const file of files) {
    if (file.name === name) for (const p of files.slice(0, -1)) await verify(p);
    if (!check(await lookup(file.name), file)) {
      await publish(file);
      await verify(file);
    }
  }
  for (const file of files) await verify(file);
}
function inspect(p) {
  const path = tarball(p);
  const pkg = JSON.parse(
    execFileSync("tar", ["-xOf", path, "package/package.json"], {
      encoding: "utf8",
    }),
  );
  assert.equal(pkg.name, p ? name + "-" + p : name);
  assert.equal(pkg.version, version);
  if (p) {
    const [os, cpu] = p.split("-");
    assert.deepEqual(pkg.os, [os]);
    assert.deepEqual(pkg.cpu, [cpu]);
    if (os === "linux") assert.deepEqual(pkg.libc, ["glibc"]);
  } else {
    assert.deepEqual(pkg.optionalDependencies, manifest.optionalDependencies);
    for (const target of platforms)
      assert.equal(pkg.optionalDependencies[name + "-" + target], version);
  }
  return { name: pkg.name, path, integrity: integrity(path) };
}
const registry = "https://registry.npmjs.org/";
async function lookup(pkg) {
  const res = await fetch(registry + pkg.replace("/", "%2f"), {
    headers: { "cache-control": "no-cache" },
    signal: AbortSignal.timeout(20000),
  });
  if (res.status === 404) return undefined;
  if (!res.ok) throw Error("registry " + res.status);
  return res.json();
}
if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const env = process.env;
  assert.equal(env.GITHUB_REPOSITORY, "hkkimlab/dooray-cli");
  assert.equal(env.GITHUB_EVENT_NAME, "push");
  assert.equal(env.GITHUB_REF, "refs/tags/v" + version);
  assert.ok(env.ACTIONS_ID_TOKEN_REQUEST_URL);
  const files = [...platforms, undefined].map(inspect);
  await release(files, {
    lookup,
    pause,
    publish(file) {
      console.log("Publishing", file.name, version, file.integrity);
      runNpm([
        "publish",
        file.path,
        "--access=public",
        "--tag=latest",
        "--ignore-scripts",
        "--provenance",
        "--registry=" + registry,
      ]);
    },
  });
}

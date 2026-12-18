import {
  mkdtempSync,
  readFileSync,
  writeFileSync,
  mkdirSync,
  existsSync,
  renameSync,
  rmSync,
} from "node:fs";
import { createServer } from "node:http";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { execFile, execFileSync, spawn } from "node:child_process";
import { promisify } from "node:util";
import { once } from "node:events";
import assert from "node:assert/strict";
import {
  name,
  version,
  native,
  platforms,
  program,
  npm,
  tarball,
  integrity,
} from "./packages.mjs";

const run = promisify(execFile);
const published = process.argv.includes("--published");
const win = process.platform === "win32";
const tmp = mkdtempSync(join(tmpdir(), "dooray install "));
const registry = createServer((req, res) => {
  const path = decodeURIComponent(req.url.slice(1));
  if (!published && path === "native.tgz") {
    res.end(readFileSync(tarball(native)));
    return;
  }
  if (!published && platforms.some((p) => path === name + "-" + p)) {
    const [, os, cpu] = path.match(/-(darwin|linux|win32)-(x64|arm64)$/);
    const dist = {
      tarball: origin + "/native.tgz",
      integrity: integrity(tarball(native)),
    };
    res.setHeader("content-type", "application/json");
    res.end(
      JSON.stringify({
        name: path,
        "dist-tags": { latest: version },
        versions: {
          [version]: {
            name: path,
            version,
            os: [os],
            cpu: [cpu],
            ...(os === "linux" ? { libc: ["glibc"] } : {}),
            dist,
          },
        },
      }),
    );
    return;
  }
  if (path.startsWith("drive/")) {
    const success =
      path ===
        "/drive/v2/drives/3000000000000000001/changes?latestRevision=9007199254740994&fileId=3000000000000000002&size=2".slice(
          1,
        ) && req.headers.authorization === "dooray-api synthetic";
    res.writeHead(success ? 200 : 403, { "content-type": "application/json" });
    res.end(
      success
        ? '{"header":{"isSuccessful":true},"result":[{"revision":9007199254740994,"extra":false}]}'
        : '{"header":{"isSuccessful":false,"resultMessage":"forbidden"}}',
    );
    return;
  }
  res.writeHead(404);
  res.end("{}");
});
registry.listen(0, "127.0.0.1");
await once(registry, "listening");
const origin = "http://127.0.0.1:" + registry.address().port;
const dir = join(tmp, "config", "dooray");
mkdirSync(dir, { recursive: true });
writeFileSync(
  join(dir, "config.yaml"),
  JSON.stringify({
    default_profile: "local",
    profiles: {
      local: { token: "synthetic", base_url: origin, file_url: origin },
    },
  }),
);
const userconfig = join(tmp, "npmrc");
writeFileSync(
  userconfig,
  "registry=https://registry.npmjs.org/\n" +
    (published ? "" : "@hkkimlab:registry=" + origin + "/\n"),
);
const env = {
  ...process.env,
  HOME: tmp,
  USERPROFILE: tmp,
  XDG_CONFIG_HOME: join(tmp, "config"),
  XDG_CACHE_HOME: join(tmp, "cache"),
  DOORAY_PROFILE: "local",
  NODE_PATH: "",
};
try {
  if (process.env.EXPECT_PLATFORM)
    assert.equal(native, process.env.EXPECT_PLATFORM);
  for (const spec of published ? [name + "@" + version, name] : [tarball()]) {
    const prefix = join(tmp, spec === name ? "latest" : "exact");
    await run(
      process.execPath,
      [
        npm,
        "install",
        "-g",
        "--include=optional",
        "--no-audit",
        "--no-fund",
        "--prefix",
        prefix,
        "--userconfig",
        userconfig,
        "--fetch-retries=1",
        spec,
      ],
      { cwd: tmp, env: { ...process.env, npm_config_userconfig: userconfig } },
    );
    const root = join(prefix, win ? "" : "lib", "node_modules", name);
    const pkg = JSON.parse(readFileSync(join(root, "package.json")));
    assert.equal(pkg.version, version);
    for (const file of [
      "npm/adapter.mjs",
      "dist/mail/backend.js",
      "dist/core/errors.js",
      "dist/sso/institution.js",
      "dist/sso/token.js",
    ])
      assert(existsSync(join(root, file)), file);
    assert(!existsSync(join(root, "dist/bin.js")));
    for (const p of platforms) {
      assert.equal(pkg.optionalDependencies[name + "-" + p], version);
      assert.equal(
        existsSync(join(root, "node_modules", name + "-" + p)),
        p === native,
      );
    }
    const binary = join(
      root,
      "node_modules",
      name + "-" + native,
      "bin",
      program,
    );
    assert.equal(
      execFileSync(binary, ["--version"], { encoding: "utf8" }).trim(),
      version,
    );
    const actual = JSON.parse(
      readFileSync(
        join(root, "node_modules", name + "-" + native, "package.json"),
      ),
    );
    assert.equal(actual.name, name + "-" + native);
    assert.equal(actual.version, version);
    assert.deepEqual(actual.os, [process.platform]);
    assert.deepEqual(actual.cpu, [process.arch]);
    if (process.platform === "linux") assert.deepEqual(actual.libc, ["glibc"]);
    const launcher = join(
      prefix,
      win ? "" : "bin",
      win ? "dooray.cmd" : "dooray",
    );
    const invoke = async (...args) => {
      try {
        const opts = { env, cwd: tmp, timeout: 15000 };
        const cmdline =
          '"' + [launcher, ...args].map((a) => '"' + a + '"').join(" ") + '"';
        const r = win
          ? await run("cmd.exe", ["/d", "/s", "/c", cmdline], {
              ...opts,
              windowsVerbatimArguments: true,
            })
          : await run(launcher, args, opts);
        return { ...r, code: 0 };
      } catch (e) {
        return e;
      }
    };
    assert.equal((await invoke("--version")).stdout.trim(), version);
    assert.match((await invoke("--help")).stdout, /Usage: dooray/);
    const args = [
      "drive",
      "changes",
      "--drive",
      "3000000000000000001",
      "-o",
      "json",
    ];
    const ok = await invoke(
      ...args,
      "--since",
      "9007199254740994",
      "--file-id",
      "3000000000000000002",
      "--size",
      "2",
    );
    assert.equal(ok.code, 0, ok.stderr);
    assert.deepEqual(JSON.parse(ok.stdout), [
      { revision: "9007199254740994", extra: false },
    ]);
    const error = await invoke(...args);
    assert.equal(error.code, 3);
    assert.equal(JSON.parse(error.stdout).error.code, 3);
    assert.equal((await invoke("unknown")).code, 2);
    const spaced = await invoke("config", "set", "hooks.mock", "a b");
    assert.equal(spaced.code, 0, spaced.stderr);
    assert(readFileSync(join(dir, "config.yaml"), "utf8").includes("a b"));
    if (!win) {
      const child = spawn(
        launcher,
        ["auth", "login", "--profile", "throwaway"],
        { env, cwd: tmp, timeout: 15000 },
      );
      const exit = once(child, "exit");
      const [prompt] = await once(child.stderr, "data");
      assert.match(String(prompt), /API token/);
      child.kill("SIGTERM");
      assert.deepEqual(await exit, [null, "SIGTERM"]);
    }
    renameSync(binary, binary + ".disabled");
    const missing = await invoke("--version");
    assert.equal(missing.code, 1);
    assert.match(missing.stderr, /--include=optional/);
    renameSync(binary + ".disabled", binary);
    console.log(native, version, devLabel(spec), "passed");
    if (!published && process.argv.includes("--live-drive"))
      execFileSync(process.execPath, ["scripts/live-drive.mjs", launcher], {
        stdio: "inherit",
      });
    if (process.argv.includes("--live"))
      execFileSync(
        process.execPath,
        [
          "scripts/live-read.mjs",
          ...process.argv.slice(process.argv.indexOf("--live") + 1),
          launcher,
        ],
        { stdio: "inherit" },
      );
  }
} finally {
  registry.close();
  rmSync(tmp, { recursive: true, force: true });
}
function devLabel(spec) {
  return published ? spec : "local tarball";
}

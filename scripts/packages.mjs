import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  chmodSync,
  copyFileSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { join, resolve } from "node:path";
import { tmpdir } from "node:os";
import { fileURLToPath } from "node:url";
import { createRequire } from "node:module";

export const root = fileURLToPath(new URL("../", import.meta.url));
export const manifest = createRequire(import.meta.url)("../package.json");
export const { name, version } = manifest;
export const platforms = [
  "darwin-arm64",
  "darwin-x64",
  "linux-arm64",
  "linux-x64",
  "win32-arm64",
  "win32-x64",
];
export const native = process.platform + "-" + process.arch;
export const program = process.platform === "win32" ? "dooray.exe" : "dooray";
export const dist = resolve("artifacts");
export const tarball = (platform) =>
  join(
    dist,
    "hkkimlab-dooray-cli" +
      (platform ? "-" + platform : "") +
      "-" +
      version +
      ".tgz",
  );
export const integrity = (file) =>
  "sha512-" + createHash("sha512").update(readFileSync(file)).digest("base64");
export const npm = process.env.npm_execpath;
export function runNpm(args, cwd = root) {
  if (!npm) throw Error("Use npm run to invoke this script");
  return execFileSync(process.execPath, [npm, ...args], {
    cwd,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "inherit"],
  });
}
export function buildMain() {
  if (
    !platforms.every(
      (p) => manifest.optionalDependencies[name + "-" + p] === version,
    )
  )
    throw Error("platform version mismatch");
  mkdirSync(dist, { recursive: true });
  runNpm(["pack", "--ignore-scripts", "--silent", "--pack-destination", dist]);
}
export function buildNative(binary) {
  if (!platforms.includes(native)) throw Error("Unsupported platform");
  if (
    execFileSync(binary, ["--version"], { encoding: "utf8" }).trim() !== version
  )
    throw Error("binary version mismatch");
  const dir = mkdtempSync(join(tmpdir(), "dooray-native-"));
  try {
    mkdirSync(join(dir, "bin"));
    const target = join(dir, "bin", program);
    copyFileSync(binary, target);
    chmodSync(target, 0o755);
    const pkg = {
      name: name + "-" + native,
      version,
      os: [process.platform],
      cpu: [process.arch],
      license: manifest.license,
      repository: manifest.repository,
      publishConfig: manifest.publishConfig,
      files: ["bin"],
    };
    if (process.platform === "linux") pkg.libc = ["glibc"];
    writeFileSync(join(dir, "package.json"), JSON.stringify(pkg, null, 2));
    copyFileSync(join(root, "LICENSE"), join(dir, "LICENSE"));
    mkdirSync(dist, { recursive: true });
    runNpm(["pack", "--silent", "--pack-destination", dist], dir);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

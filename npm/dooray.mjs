#!/usr/bin/env node
import { spawn } from "node:child_process";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";

const require = createRequire(import.meta.url);
const pkg = "@hkkimlab/dooray-cli-" + process.platform + "-" + process.arch;
const version = require("../package.json").version;
const recovery = () => {
  console.error(
    `Missing or incompatible ${pkg}@${version}. Run npm install -g --include=optional @hkkimlab/dooray-cli@${version} on a supported platform.`,
  );
  process.exitCode = 1;
};
function main() {
  let bin;
  try {
    if (require(pkg + "/package.json").version !== version) return recovery();
    bin = require.resolve(
      pkg + "/bin/dooray" + (process.platform === "win32" ? ".exe" : ""),
    );
  } catch {
    return recovery();
  }
  const child = spawn(bin, process.argv.slice(2), {
    stdio: "inherit",
    env: {
      ...process.env,
      DOORAY_NODE: process.execPath,
      DOORAY_NODE_ADAPTER: fileURLToPath(
        new URL("adapter.mjs", import.meta.url),
      ),
    },
  });
  const signals = ["SIGINT", "SIGTERM", "SIGHUP"];
  const handlers = signals.map((sig) => () => {
    if (child.exitCode === null && !child.killed) child.kill(sig);
  });
  signals.forEach((sig, i) => process.on(sig, handlers[i]));
  child.on("error", recovery);
  child.on("exit", (code, signal) => {
    signals.forEach((sig, i) => process.off(sig, handlers[i]));
    if (signal) process.kill(process.pid, signal);
    else process.exitCode = code ?? 1;
  });
}
main();

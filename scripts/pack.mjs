import { execFileSync } from "node:child_process";
import { join } from "node:path";
import { program, buildMain, buildNative } from "./packages.mjs";
const mode = process.argv[2] ?? "both";
if (mode !== "native") buildMain();
if (mode !== "main") {
  const binary =
    process.argv[3] ??
    join(
      JSON.parse(
        execFileSync(
          "cargo",
          ["metadata", "--no-deps", "--format-version", "1"],
          { encoding: "utf8" },
        ),
      ).target_directory,
      "release",
      program,
    );
  buildNative(binary);
}

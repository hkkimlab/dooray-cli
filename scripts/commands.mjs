import { buildProgram } from "../dist/cli.js";
import { writeFileSync, readFileSync } from "node:fs";
const rows = [];
function walk(c, path = []) {
  const opts = c.options
    .filter((o) => o.long !== "--version")
    .map((o) => [o.flags, o.description, o.mandatory, o.defaultValue ?? null]);
  const args = c.registeredArguments.map((a) => [
    a.name(),
    a.required,
    a.variadic,
  ]);
  if (!c.commands.length)
    rows.push([
      path.join(" "),
      args
        .map(([n, r, v]) =>
          r
            ? "<" + n + (v ? "..." : "") + ">"
            : "[" + n + (v ? "..." : "") + "]",
        )
        .join(" "),
      opts.map((o) => o[0] + (o[2] ? "*" : "")).join(" "),
    ]);
  return {
    name: c.name(),
    help: c.helpInformation(),
    aliases: c.aliases(),
    opts,
    args,
    children: c.commands.map((d) => walk(d, [...path, d.name()])),
  };
}
const schema = walk(buildProgram({}));
const file = "crates/dooray-cli/commands.json";
const doc = readFileSync("docs/rust-port.md", "utf8");
if (process.argv.includes("--check")) {
  if (
    JSON.stringify(JSON.parse(readFileSync(file, "utf8"))) !==
    JSON.stringify(schema)
  )
    throw Error("CLI schema mismatch");
  for (const row of rows) {
    const prefix =
      "| " +
      row
        .map((v) => (v ? "`" + v.replaceAll("|", "\\|") + "`" : ""))
        .join(" | ") +
      " | ";
    if (!doc.includes(prefix))
      throw Error("Missing command or options in docs: " + row[0]);
  }
  console.log(rows.length, "commands checked");
} else {
  writeFileSync(file, JSON.stringify(schema, null, 1) + "\n");
}

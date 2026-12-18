import { readFileSync } from "node:fs";
const r = await fetch(process.env.MOCK_RPC, {
  method: "POST",
  body: readFileSync(0),
});
const { value, progress } = await r.json();
for (const line of progress) console.error(line);
process.stdout.write(JSON.stringify(value ?? null));

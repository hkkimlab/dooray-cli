// Only the external browser and mail protocol drivers live here. Never pass secrets via argv.
import { readFileSync } from "node:fs";
const { operation, args, quiet } = JSON.parse(readFileSync(0, "utf8"));
try {
  let result;
  if (operation === "sso") {
    const { scrapeToken } = await import("../dist/sso/institution.js");
    result = await scrapeToken(...args, (n, s) => {
      if (!quiet) console.error(`[${String(n).padStart(3)}%] ${s}`);
    });
  } else {
    const { imapBackend } = await import("../dist/mail/backend.js");
    result = await imapBackend()[operation](...args);
  }
  process.stdout.write(JSON.stringify(result ?? null));
} catch (error) {
  process.exitCode = error.exit ?? 1;
}

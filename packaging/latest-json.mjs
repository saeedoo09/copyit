// Writes the updater's latest.json: node latest-json.mjs <version> <setup.exe>
// The setup must already be signed with `tauri signer sign` (setup.exe.sig).
import { readFileSync } from "node:fs";
import { basename } from "node:path";

const [version, setup] = process.argv.slice(2);
const url = `https://github.com/saeedoo09/copyit/releases/download/v${version}/${basename(setup)}`;
const entry = { signature: readFileSync(`${setup}.sig`, "utf8").trim(), url };
console.log(JSON.stringify({
  version,
  notes: `copyIT ${version}`,
  pub_date: new Date().toISOString(),
  platforms: { "windows-x86_64": entry, "windows-x86_64-nsis": entry },
}, null, 2));

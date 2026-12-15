// Removes the local user name from raw logs before they are committed: home-folder paths become
// `<home>` (in every spelling the tools use) and the owner column of `ls -l` output becomes `user`.
// Usage: node --experimental-transform-types harness/scrub.ts <dir>   (rewrites the files in place)
import { readFileSync, writeFileSync } from "node:fs";
import { homedir, userInfo } from "node:os";
import { join } from "node:path";
import { listFiles } from "./util.ts";

function escape(s: string): string {
  return s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

export function scrubText(text: string): string {
  const user = userInfo().username;
  const home = homedir(); // C:\Users\name
  const parts = home.split(/[\\/]/).filter((p) => p !== "");
  const drive = (parts[0] ?? "C:").replace(":", "");
  const rest = parts.slice(1);
  // C:\Users\name, C:\\Users\\name (JSON), C:/Users/name, /c/Users/name, C--Users-name (Claude project dirs)
  const sep = String.raw`(?:\\\\|\\|/)+`;
  const pathRe = new RegExp(`(?:${escape(drive)}:|/${escape(drive.toLowerCase())})${sep}${rest.map(escape).join(sep)}`, "gi");
  let out = text.replace(pathRe, "<home>");
  out = out.replace(new RegExp(`${escape(drive)}--${rest.map(escape).join("-")}`, "gi"), "<home>");
  out = out.replace(new RegExp(`(\\s\\d+ )${escape(user)}( \\d+ )`, "g"), "$1user$2");
  return out;
}

export function scrubDir(dir: string): void {
  for (const f of listFiles(dir)) {
    const full = join(dir, f);
    const text = readFileSync(full, "utf8");
    const clean = scrubText(text);
    if (clean !== text) writeFileSync(full, clean);
  }
}

if (import.meta.main) {
  const dir = process.argv[2];
  if (dir === undefined) {
    console.error("usage: scrub.ts <dir>");
    process.exit(64);
  }
  scrubDir(dir);
}

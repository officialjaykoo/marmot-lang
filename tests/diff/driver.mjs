// Runs a tests/diff program under Node: `node --experimental-transform-types driver.mjs file.marmot.ts`.
// The program's `main(cli)` returns { code, stdout, stderr } as marmot's `Exit`.
import { pathToFileURL } from "node:url";

const m = await import(pathToFileURL(process.argv[2]).href);
const r = m.main({ args: process.argv.slice(3), flags: new Map() });
process.stdout.write(r.stdout);
process.stderr.write(r.stderr);
process.exitCode = r.code;

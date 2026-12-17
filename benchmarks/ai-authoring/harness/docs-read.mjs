// Analysis only (does not change a run): per marmot session, characters of documentation read
// (Read results of non-source files, Grep results, shell output of commands that print .md/.txt/docs,
// `marmot explain`), and the time of the first .marmot.ts write. Usage: node harness/docs-read.mjs <ai-authoring dir> <run id> [--verbose]
import { readFileSync, existsSync } from "node:fs";
import { join } from "node:path";

const [root, runId] = process.argv.slice(2);
const tasks = ["t1_invoice_total", "t2_top_words", "t3_apply_events", "t4_check_config", "t5_csv_summary", "t6_docs_index", "t7_notes_api"];
const verbose = process.argv.includes("--verbose");
const text = (c) => (typeof c === "string" ? c : Array.isArray(c) ? c.map((x) => x?.text ?? "").join("\n") : "");
let sum = 0;
for (const task of tasks) {
  const f = join(root, "runs", runId, "marmot", task, "transcript.jsonl");
  if (!existsSync(f)) continue;
  const uses = new Map();
  let docs = 0;
  let firstWrite = null;
  const items = [];
  for (const line of readFileSync(f, "utf8").split("\n")) {
    if (!line.trim()) continue;
    const { t, e } = JSON.parse(line);
    const content = e?.message?.content;
    if (!Array.isArray(content)) continue;
    for (const c of content) {
      if (c.type === "tool_use") {
        uses.set(c.id, { t, name: c.name, input: c.input });
        const p = String(c.input?.file_path ?? "");
        const shellWrite = (c.name === "Bash" || c.name === "PowerShell") && />\s*["']?[\w./-]*\.marmot\.ts|Set-Content[^\n]*\.marmot\.ts|Out-File[^\n]*\.marmot\.ts/.test(String(c.input?.command ?? ""));
        if ((((c.name === "Write" || c.name === "Edit") && p.endsWith(".marmot.ts")) || shellWrite) && firstWrite === null) firstWrite = t;
      }
      if (c.type === "tool_result") {
        const u = uses.get(c.tool_use_id);
        if (!u) continue;
        const out = text(c.content);
        let isDoc = false;
        let label = "";
        if (u.name === "Read") {
          const p = String(u.input.file_path).replace(/\\/g, "/");
          isDoc = !p.endsWith(".marmot.ts") && !p.endsWith(".mjs");
          label = `Read ${p.split("/").slice(-2).join("/")}`;
        } else if (u.name === "Grep" || u.name === "Glob") {
          isDoc = u.name === "Grep";
          label = `${u.name} ${u.input.pattern} ${u.input.path ?? ""}`;
        } else if (u.name === "Bash" || u.name === "PowerShell") {
          const cmd = String(u.input.command);
          isDoc = /marmot(\.exe)?\s+explain|\b(cat|type|Get-Content|head|tail|sed|grep|rg|Select-String)\b[^\n]*(\.md|\.txt|docs)/.test(cmd);
          label = `${u.name}: ${cmd.slice(0, 160).replace(/\n/g, " ⏎ ")}`;
        } else label = u.name;
        if (isDoc) docs += out.length;
        items.push({ t: u.t, label, isDoc, chars: out.length, err: c.is_error === true });
      }
    }
  }
  sum += docs;
  console.log(`${task}: docs read ${docs} chars, first .marmot.ts write at ${firstWrite === null ? "-" : (firstWrite / 1000).toFixed(1) + "s"}`);
  if (verbose) for (const i of items) console.log(`   ${(i.t / 1000).toFixed(1)}s ${i.isDoc ? "[doc " + i.chars + "]" : ""}${i.err ? "[err]" : ""} ${i.label}`);
}
console.log(`total docs read ${sum}`);

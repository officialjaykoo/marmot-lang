// marmot: TS syntax, no async/Promise/npm
// Intent: see intent.md. Tests: main.test.marmot.ts.

export type Doc = { path: string; title: string };

function fail(code: int, errCode: string, message: string): Exit {
  return { code, stdout: "", stderr: JSON.stringify({ error: { code: errCode, message: message } }) + "\n" };
}

export function isOutside(dir: string): boolean {
  if (dir.startsWith("/") || dir.startsWith("\\")) return true;
  if (/^[A-Za-z]:/.test(dir)) return true;
  return dir.includes("..");
}

export function titleOf(path: string, lines: string[]): string {
  for (const line of lines) {
    if (line.startsWith("# ")) {
      return line.slice(2).trim();
    }
  }
  const name = paths.fileName(path) ?? path;
  return name.slice(0, name.length - 3);
}

export function isIndexed(path: string): boolean {
  return path.endsWith(".md") && path !== "INDEX.md";
}

export function renderIndex(docs: Doc[]): string {
  const sorted = docs.toSorted((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0));
  let out = "# Index\n\n";
  for (const d of sorted) {
    out += `- [${d.title}](${d.path})\n`;
  }
  return out;
}

export function main(cli: Cli, fs: Fs): Exit {
  const dir = cli.args[0];
  if (dir === undefined) return fail(2, "INVALID_ARGUMENTS", "missing argument dir");
  if (isOutside(dir)) return fail(1, "PATH_OUTSIDE_WORKSPACE", "dir is outside the workspace");
  const meta = fs.metadata(dir);
  if (meta.kind !== "ok" || !meta.value.isDir) return fail(1, "DIR_NOT_FOUND", "folder not found");
  const files = fs.listFiles(dir);
  if (files.kind !== "ok") return fail(1, "DIR_NOT_FOUND", "folder not found");
  const docs: Doc[] = [];
  for (const p of files.value) {
    if (!isIndexed(p)) continue;
    const lines = fs.lines(paths.joinPath(dir, p));
    const ls: string[] = lines.kind === "ok" ? lines.value : [];
    docs.push({ path: p, title: titleOf(p, ls) });
  }
  const w = fs.writeString(paths.joinPath(dir, "INDEX.md"), renderIndex(docs));
  if (w.kind !== "ok") return fail(1, "IO_ERROR", "cannot write INDEX.md");
  return { code: 0, stdout: JSON.stringify({ count: docs.length, output_path: `${dir}/INDEX.md` }) + "\n", stderr: "" };
}

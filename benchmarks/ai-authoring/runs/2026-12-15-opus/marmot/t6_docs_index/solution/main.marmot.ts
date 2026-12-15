// marmot: TS syntax, no async/Promise/npm
// Intent: see intent.md. Tests: main.test.marmot.ts. Receipt of the last verified build: VERIFIED.md.

export type DocFile = { path: string; text: string };

export function titleOf(path: string, text: string): string {
  const lines = text.split("\n");
  for (const line of lines) {
    if (line.startsWith("# ")) {
      return line.slice(2).trim();
    }
  }
  const slash = path.lastIndexOf("/");
  const name = slash >= 0 ? path.slice(slash + 1) : path;
  return name.slice(0, name.length - 3);
}

export function isIndexed(path: string): boolean {
  return path.endsWith(".md") && path !== "INDEX.md";
}

export function renderIndex(files: DocFile[]): string {
  const sorted = files.toSorted((a: DocFile, b: DocFile): number => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0));
  let out = "# Index\n\n";
  for (const f of sorted) {
    out += `- [${titleOf(f.path, f.text)}](${f.path})\n`;
  }
  return out;
}

export function isOutside(dir: string): boolean {
  if (dir.startsWith("/") || dir.startsWith("\\")) {
    return true;
  }
  if (/^[A-Za-z]:/.test(dir)) {
    return true;
  }
  return dir.split(/[\/\\]/).includes("..");
}

function fail(code: int, errCode: string, message: string): Exit {
  const body = JSON.stringify({ error: { code: errCode, message: message } });
  return { code: code, stdout: "", stderr: `${body}\n` };
}

export function main(cli: Cli, fs: Fs): Exit {
  const dir = cli.args[0];
  if (dir === undefined) {
    return fail(2, "INVALID_ARGUMENTS", "missing argument: dir");
  }
  if (isOutside(dir)) {
    return fail(1, "PATH_OUTSIDE_WORKSPACE", `path is outside the workspace: ${dir}`);
  }
  const listed = fs.listFiles(dir);
  if (listed.kind === "err") {
    if (listed.error === "OUTSIDE_ROOT") {
      return fail(1, "PATH_OUTSIDE_WORKSPACE", `path is outside the workspace: ${dir}`);
    }
    return fail(1, "DIR_NOT_FOUND", `folder not found: ${dir}`);
  }
  const base = dir.endsWith("/") ? dir : `${dir}/`;
  const files: DocFile[] = [];
  for (const p of listed.value) {
    if (isIndexed(p)) {
      const text = fs.readText(`${base}${p}`);
      if (text.kind === "err") {
        return fail(1, "DIR_NOT_FOUND", `cannot read ${p}`);
      }
      files.push({ path: p, text: text.value });
    }
  }
  const outPath = `${dir}/INDEX.md`;
  const written = fs.writeText(`${base}INDEX.md`, renderIndex(files));
  if (written.kind === "err") {
    return fail(1, "DIR_NOT_FOUND", `cannot write ${outPath}`);
  }
  const body = JSON.stringify({ count: files.length, output_path: outPath });
  return { code: 0, stdout: `${body}\n`, stderr: "" };
}

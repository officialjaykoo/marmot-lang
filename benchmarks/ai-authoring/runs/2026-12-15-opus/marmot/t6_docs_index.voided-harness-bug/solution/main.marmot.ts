// marmot: TS syntax, no async/Promise/npm
// Intent: see intent.md. Tests: main.test.marmot.ts. Receipt of the last verified build: VERIFIED.md.

export type DocEntry = { path: string; content: string };

export function isOutside(dir: string): boolean {
  if (dir.startsWith("/") || dir.startsWith("\\")) {
    return true;
  }
  if (/^[A-Za-z]:/.test(dir)) {
    return true;
  }
  return dir.includes("..");
}

export function baseName(path: string): string {
  const i = path.lastIndexOf("/");
  return i >= 0 ? path.slice(i + 1) : path;
}

export function titleOf(path: string, content: string): string {
  const lines = content.split("\n");
  for (const line of lines) {
    if (line.startsWith("# ")) {
      return line.slice(2).trim();
    }
  }
  const name = baseName(path);
  return name.slice(0, name.length - 3);
}

export function isIndexed(path: string): boolean {
  return path.endsWith(".md") && path !== "INDEX.md";
}

export function buildIndex(entries: DocEntry[]): string {
  const sorted = entries.toSorted((a: DocEntry, b: DocEntry): number =>
    a.path < b.path ? -1 : a.path > b.path ? 1 : 0
  );
  let out = "# Index\n\n";
  for (const e of sorted) {
    out += `- [${titleOf(e.path, e.content)}](${e.path})\n`;
  }
  return out;
}

export function stripTrailingSlashes(dir: string): string {
  let end: int = 0;
  for (let i = 0; i < dir.length; i++) {
    if (dir.charAt(i) !== "/") {
      end = i + 1;
    }
  }
  return end === 0 ? dir : dir.slice(0, end);
}

function fail(code: int, errCode: string, message: string): Exit {
  const body = { error: { code: errCode, message: message } };
  return { code: code, stdout: "", stderr: JSON.stringify(body) + "\n" };
}

export function main(cli: Cli, fs: Fs): Exit {
  const dirArg = cli.args[0];
  if (dirArg === undefined) {
    return fail(2, "INVALID_ARGUMENTS", "missing argument: dir");
  }
  const dir: string = dirArg;
  if (isOutside(dir)) {
    return fail(1, "PATH_OUTSIDE_WORKSPACE", "dir is outside the workspace");
  }
  const base = stripTrailingSlashes(dir);
  const listed = fs.listFiles(base);
  if (listed.kind === "err") {
    if (listed.error === "OUTSIDE_ROOT") {
      return fail(1, "PATH_OUTSIDE_WORKSPACE", "dir is outside the workspace");
    }
    return fail(1, "DIR_NOT_FOUND", `folder not found: ${dir}`);
  }
  const entries: DocEntry[] = [];
  for (const p of listed.value) {
    if (isIndexed(p)) {
      const text = fs.readText(`${base}/${p}`);
      if (text.kind === "err") {
        return fail(1, "IO_ERROR", `cannot read ${p}`);
      }
      entries.push({ path: p, content: text.value });
    }
  }
  const content = buildIndex(entries);
  const outPath = `${base}/INDEX.md`;
  const written = fs.writeText(outPath, content);
  if (written.kind === "err") {
    return fail(1, "IO_ERROR", `cannot write ${outPath}`);
  }
  const result = { count: entries.length, output_path: `${dir}/INDEX.md` };
  return { code: 0, stdout: JSON.stringify(result) + "\n", stderr: "" };
}

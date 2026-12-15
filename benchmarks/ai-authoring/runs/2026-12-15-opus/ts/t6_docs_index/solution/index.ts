import * as fs from "node:fs";
import * as path from "node:path";

type CliResult = { exitCode: number; stdout: string; stderr: string };

function fail(exitCode: number, code: string, message: string): CliResult {
  return { exitCode, stdout: "", stderr: JSON.stringify({ error: { code, message } }) + "\n" };
}

function compareCodePoints(a: string, b: string): number {
  const ca = Array.from(a);
  const cb = Array.from(b);
  const n = Math.min(ca.length, cb.length);
  for (let i = 0; i < n; i++) {
    const x = ca[i]?.codePointAt(0) ?? 0;
    const y = cb[i]?.codePointAt(0) ?? 0;
    if (x !== y) return x - y;
  }
  return ca.length - cb.length;
}

function collect(root: string, rel: string, out: string[]): void {
  const abs = rel === "" ? root : path.join(root, rel);
  for (const entry of fs.readdirSync(abs, { withFileTypes: true })) {
    const childRel = rel === "" ? entry.name : `${rel}/${entry.name}`;
    if (entry.isDirectory()) {
      collect(root, childRel, out);
    } else if (entry.isFile() && entry.name.endsWith(".md")) {
      if (childRel === "INDEX.md") continue;
      out.push(childRel);
    }
  }
}

function titleOf(content: string, relPath: string): string {
  for (const line of content.split("\n")) {
    if (line.startsWith("# ")) return line.slice(2).trim();
  }
  const name = relPath.split("/").pop() ?? relPath;
  return name.slice(0, -3);
}

export function docs_index(input: {
  args: Record<string, unknown>;
  flags: Record<string, unknown>;
  workspaceDir: string;
}): CliResult {
  try {
    const dir = input.args["dir"];
    if (typeof dir !== "string" || dir === "") {
      return fail(2, "INVALID_ARGUMENTS", "Argument 'dir' is required and must be a string");
    }
    if (path.isAbsolute(dir) || path.win32.isAbsolute(dir) || path.posix.isAbsolute(dir) || dir.includes("..")) {
      return fail(1, "PATH_OUTSIDE_WORKSPACE", "Path is outside the workspace");
    }
    const absDir = path.resolve(input.workspaceDir, dir);
    let isDir = false;
    try {
      isDir = fs.statSync(absDir).isDirectory();
    } catch {
      isDir = false;
    }
    if (!isDir) return fail(1, "DIR_NOT_FOUND", `Directory not found: ${dir}`);

    const files: string[] = [];
    collect(absDir, "", files);
    files.sort(compareCodePoints);

    let text = "# Index\n\n";
    for (const rel of files) {
      const content = fs.readFileSync(path.join(absDir, rel), "utf8");
      text += `- [${titleOf(content, rel)}](${rel})\n`;
    }
    fs.writeFileSync(path.join(absDir, "INDEX.md"), text, "utf8");

    return {
      exitCode: 0,
      stdout: JSON.stringify({ count: files.length, output_path: `${dir}/INDEX.md` }) + "\n",
      stderr: "",
    };
  } catch (e) {
    const message = e instanceof Error ? e.message : String(e);
    return fail(1, "INTERNAL_ERROR", message);
  }
}

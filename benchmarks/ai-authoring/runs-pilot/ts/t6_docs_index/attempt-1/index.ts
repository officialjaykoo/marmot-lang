import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { isAbsolute, join } from "node:path";

type CliResult = { exitCode: number; stdout: string; stderr: string };

function fail(exitCode: number, code: string, message: string): CliResult {
  return { exitCode, stdout: "", stderr: `${JSON.stringify({ error: { code, message } })}\n` };
}

function compareCodePoints(a: string, b: string): number {
  const ca = Array.from(a);
  const cb = Array.from(b);
  const n = Math.min(ca.length, cb.length);
  for (let i = 0; i < n; i++) {
    const x = ca[i]?.codePointAt(0) ?? 0;
    const y = cb[i]?.codePointAt(0) ?? 0;
    if (x !== y) return x < y ? -1 : 1;
  }
  return ca.length - cb.length;
}

function collect(absDir: string, rel: string, out: string[]): void {
  const entries = readdirSync(join(absDir, rel), { withFileTypes: true });
  for (const entry of entries) {
    const relPath = rel === "" ? entry.name : `${rel}/${entry.name}`;
    if (entry.isDirectory()) {
      collect(absDir, relPath, out);
    } else if (entry.isFile() && entry.name.endsWith(".md")) {
      if (rel === "" && entry.name === "INDEX.md") continue;
      out.push(relPath);
    }
  }
}

function titleOf(content: string, relPath: string): string {
  for (const line of content.split("\n")) {
    const clean = line.endsWith("\r") ? line.slice(0, -1) : line;
    if (clean.startsWith("# ")) return clean.slice(2).trim();
  }
  const name = relPath.slice(relPath.lastIndexOf("/") + 1);
  return name.slice(0, -".md".length);
}

export async function docs_index(input: {
  args: Record<string, unknown>;
  flags: Record<string, unknown>;
  workspaceDir: string;
}): Promise<CliResult> {
  try {
    const dir = input.args["dir"];
    if (typeof dir !== "string") {
      return fail(2, "INVALID_ARGUMENTS", "dir must be a string");
    }
    const segments = dir.split(/[\\/]/);
    if (
      dir === "" ||
      isAbsolute(dir) ||
      dir.startsWith("/") ||
      dir.startsWith("\\") ||
      /^[A-Za-z]:/.test(dir) ||
      segments.includes("..")
    ) {
      return fail(1, "PATH_OUTSIDE_WORKSPACE", "dir is outside the workspace");
    }
    const absDir = join(input.workspaceDir, dir);
    if (!existsSync(absDir) || !statSync(absDir).isDirectory()) {
      return fail(1, "DIR_NOT_FOUND", `folder not found: ${dir}`);
    }
    const files: string[] = [];
    collect(absDir, "", files);
    files.sort(compareCodePoints);
    let text = "# Index\n\n";
    for (const relPath of files) {
      const content = readFileSync(join(absDir, relPath), "utf8");
      text += `- [${titleOf(content, relPath)}](${relPath})\n`;
    }
    writeFileSync(join(absDir, "INDEX.md"), text);
    const outputPath = `${dir}/INDEX.md`;
    return {
      exitCode: 0,
      stdout: `${JSON.stringify({ count: files.length, output_path: outputPath })}\n`,
      stderr: "",
    };
  } catch (e) {
    return fail(1, "INTERNAL_ERROR", e instanceof Error ? e.message : String(e));
  }
}

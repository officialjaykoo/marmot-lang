import { readdir, readFile, stat, writeFile } from "node:fs/promises";
import { isAbsolute, join, resolve, sep } from "node:path";
import { z } from "zod";

class DomainError extends Error {
  readonly code: string;

  constructor(code: string, message: string) {
    super(message);
    this.name = "DomainError";
    this.code = code;
  }
}

interface CliResult {
  exitCode: number;
  stdout: string;
  stderr: string;
}

interface CommandInput {
  args: Record<string, unknown>;
  flags: Record<string, unknown>;
  workspaceDir: string;
}

const argsSchema = z.object({ dir: z.string().min(1) });

function cliError(exitCode: number, code: string, message: string): CliResult {
  return { exitCode, stdout: "", stderr: `${JSON.stringify({ error: { code, message } })}\n` };
}

function resolveInWorkspace(root: string, relative: string): string {
  const segments = relative.split(/[\\/]/);
  if (isAbsolute(relative) || segments.includes("..")) {
    throw new DomainError("PATH_OUTSIDE_WORKSPACE", `Path escapes the workspace: ${relative}`);
  }
  const full = resolve(root, relative);
  if (full !== root && !full.startsWith(root + sep)) {
    throw new DomainError("PATH_OUTSIDE_WORKSPACE", `Path escapes the workspace: ${relative}`);
  }
  return full;
}

function compareCodePoints(a: string, b: string): number {
  const left = Array.from(a, (ch) => ch.codePointAt(0) ?? 0);
  const right = Array.from(b, (ch) => ch.codePointAt(0) ?? 0);
  for (let i = 0; i < Math.min(left.length, right.length); i += 1) {
    const diff = (left[i] ?? 0) - (right[i] ?? 0);
    if (diff !== 0) {
      return diff;
    }
  }
  return left.length - right.length;
}

/** Collects relative paths (with "/" separators) of all files under `base`. */
async function walk(base: string, prefix: string, out: string[]): Promise<void> {
  const entries = await readdir(join(base, prefix), { withFileTypes: true });
  for (const entry of entries) {
    const rel = prefix === "" ? entry.name : `${prefix}/${entry.name}`;
    if (entry.isDirectory()) {
      await walk(base, rel, out);
    } else if (entry.isFile()) {
      out.push(rel);
    }
  }
}

function titleOf(text: string, rel: string): string {
  for (const line of text.split(/\r?\n/)) {
    if (line.startsWith("# ")) {
      return line.slice(2).trim();
    }
  }
  const name = rel.slice(rel.lastIndexOf("/") + 1);
  return name.slice(0, name.length - ".md".length);
}

export async function docs_index(input: CommandInput): Promise<CliResult> {
  const args = argsSchema.safeParse(input.args);
  if (!args.success) {
    return cliError(2, "INVALID_ARGUMENTS", "Expected a dir argument");
  }
  const dir = args.data.dir;
  try {
    const full = resolveInWorkspace(input.workspaceDir, dir);
    let isDir = false;
    try {
      isDir = (await stat(full)).isDirectory();
    } catch {
      isDir = false;
    }
    if (!isDir) {
      throw new DomainError("DIR_NOT_FOUND", `Folder not found: ${dir}`);
    }

    const files: string[] = [];
    await walk(full, "", files);
    const indexed = files.filter((rel) => rel.endsWith(".md") && rel !== "INDEX.md");
    indexed.sort(compareCodePoints);

    let content = "# Index\n\n";
    for (const rel of indexed) {
      const text = await readFile(join(full, rel), "utf8");
      content += `- [${titleOf(text, rel)}](${rel})\n`;
    }
    await writeFile(join(full, "INDEX.md"), content, "utf8");

    const stdout = `${JSON.stringify({ count: indexed.length, output_path: `${dir}/INDEX.md` })}\n`;
    return { exitCode: 0, stdout, stderr: "" };
  } catch (err) {
    if (err instanceof DomainError) {
      return cliError(1, err.code, err.message);
    }
    return cliError(1, "INTERNAL_ERROR", err instanceof Error ? err.message : "Unexpected error");
  }
}

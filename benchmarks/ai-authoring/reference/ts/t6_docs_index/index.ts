import { mkdir, readFile, readdir, stat, writeFile } from "node:fs/promises";
import { dirname, isAbsolute, join, resolve, sep } from "node:path";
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

async function listMarkdown(root: string, prefix: string): Promise<string[]> {
  const found: string[] = [];
  const entries = await readdir(join(root, prefix), { withFileTypes: true });
  for (const entry of entries) {
    const rel = prefix === "" ? entry.name : `${prefix}/${entry.name}`;
    if (entry.isDirectory()) {
      found.push(...(await listMarkdown(root, rel)));
    } else if (entry.name.endsWith(".md")) {
      found.push(rel);
    }
  }
  return found;
}

function titleOf(content: string, rel: string): string {
  const heading = content.split("\n").find((line) => line.startsWith("# "));
  if (heading !== undefined) {
    return heading.slice(2).trim();
  }
  const name = rel.split("/").pop() ?? rel;
  return name.slice(0, -3);
}

export async function docs_index(input: CommandInput): Promise<CliResult> {
  const args = argsSchema.safeParse(input.args);
  if (!args.success) {
    return cliError(2, "INVALID_ARGUMENTS", "Expected a dir argument");
  }
  try {
    const dir = args.data.dir;
    const root = resolveInWorkspace(input.workspaceDir, dir);
    const info = await stat(root).catch(() => null);
    if (info === null || !info.isDirectory()) {
      throw new DomainError("DIR_NOT_FOUND", `Folder not found: ${dir}`);
    }
    const files = (await listMarkdown(root, ""))
      .filter((rel) => rel !== "INDEX.md")
      .sort(compareCodePoints);
    let content = "# Index\n\n";
    for (const rel of files) {
      const text = await readFile(join(root, rel), "utf8");
      content += `- [${titleOf(text, rel)}](${rel})\n`;
    }
    await mkdir(dirname(join(root, "INDEX.md")), { recursive: true });
    await writeFile(join(root, "INDEX.md"), content, "utf8");
    return {
      exitCode: 0,
      stdout: `${JSON.stringify({ count: files.length, output_path: `${dir}/INDEX.md` })}\n`,
      stderr: "",
    };
  } catch (err) {
    if (err instanceof DomainError) {
      return cliError(1, err.code, err.message);
    }
    throw err;
  }
}

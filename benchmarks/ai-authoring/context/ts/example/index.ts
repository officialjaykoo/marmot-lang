import type { Database } from "bun:sqlite";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { dirname, isAbsolute, resolve, sep } from "node:path";
import { Hono } from "hono";
import { z } from "zod";

// ---------- Shared error type ----------

export class DomainError extends Error {
  readonly code: string;

  constructor(code: string, message: string) {
    super(message);
    this.name = "DomainError";
    this.code = code;
  }
}

// ---------- normalize_tags ----------

const MAX_TAGS = 5;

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

export async function normalize_tags(args: {
  tags: string[];
}): Promise<{ tags: string[]; count: number }> {
  const cleaned = args.tags.map((tag) => tag.trim().toLowerCase()).filter((tag) => tag !== "");
  const tags = [...new Set(cleaned)].sort(compareCodePoints);
  if (tags.length > MAX_TAGS) {
    throw new DomainError("TOO_MANY_TAGS", `At most ${MAX_TAGS} distinct tags are allowed`);
  }
  return { tags, count: tags.length };
}

// ---------- count_lines (CLI) ----------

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

const countLinesArgs = z.object({ path: z.string().min(1) });
const countLinesFlags = z.object({ out: z.string().min(1).optional() });

function cliError(exitCode: number, code: string, message: string): CliResult {
  return { exitCode, stdout: "", stderr: `${JSON.stringify({ error: { code, message } })}\n` };
}

/** Resolves `relative` inside `root`; absolute paths and `..` segments are rejected. */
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

function countLinesOf(text: string): { lines: number; non_empty: number } {
  const rows = text.split("\n");
  if (rows[rows.length - 1] === "") {
    rows.pop();
  }
  return { lines: rows.length, non_empty: rows.filter((row) => row.trim() !== "").length };
}

export async function count_lines(input: CommandInput): Promise<CliResult> {
  const args = countLinesArgs.safeParse(input.args);
  const flags = countLinesFlags.safeParse(input.flags);
  if (!args.success || !flags.success) {
    return cliError(2, "INVALID_ARGUMENTS", "Expected a path argument and an optional --out flag");
  }
  try {
    const source = resolveInWorkspace(input.workspaceDir, args.data.path);
    const outPath = flags.data.out ?? "counts.json";
    const target = resolveInWorkspace(input.workspaceDir, outPath);

    let text: string;
    try {
      text = await readFile(source, "utf8");
    } catch {
      throw new DomainError("FILE_NOT_FOUND", `File not found: ${args.data.path}`);
    }
    const counts = countLinesOf(text);

    await mkdir(dirname(target), { recursive: true });
    await writeFile(target, JSON.stringify(counts), "utf8");
    const stdout = `${JSON.stringify({ output_path: outPath, lines: counts.lines })}\n`;
    return { exitCode: 0, stdout, stderr: "" };
  } catch (err) {
    if (err instanceof DomainError) {
      return cliError(1, err.code, err.message);
    }
    throw err;
  }
}

// ---------- Bookmarks HTTP API ----------

interface Bookmark {
  id: string;
  url: string;
  title: string;
}

const bookmarkBody = z.object({
  url: z.string().min(1).max(200),
  title: z.string().min(1).max(80),
});

function errorBody(code: string, message: string): { error: { code: string; message: string } } {
  return { error: { code, message } };
}

export function createApp(db: Database): Hono {
  db.run(
    "CREATE TABLE IF NOT EXISTS bookmarks (id TEXT PRIMARY KEY, url TEXT NOT NULL, title TEXT NOT NULL)",
  );
  const app = new Hono();

  app.post("/v1/bookmarks", async (c) => {
    const body = bookmarkBody.safeParse(await c.req.json().catch(() => null));
    if (!body.success) {
      return c.json(
        errorBody("VALIDATION_ERROR", body.error.issues.map((i) => i.message).join("; ")),
        400,
      );
    }
    const bookmark: Bookmark = { id: crypto.randomUUID(), ...body.data };
    db.query("INSERT INTO bookmarks (id, url, title) VALUES (?, ?, ?)").run(
      bookmark.id,
      bookmark.url,
      bookmark.title,
    );
    return c.json(bookmark, 201);
  });

  app.get("/v1/bookmarks/:id", (c) => {
    const row = db
      .query<Bookmark, [string]>("SELECT id, url, title FROM bookmarks WHERE id = ?")
      .get(c.req.param("id"));
    if (row === null) {
      return c.json(errorBody("BOOKMARK_NOT_FOUND", "Bookmark not found"), 404);
    }
    return c.json(row);
  });

  app.get("/v1/bookmarks", (c) => {
    const items = db
      .query<Bookmark, []>("SELECT id, url, title FROM bookmarks ORDER BY title ASC")
      .all();
    return c.json({ items });
  });

  return app;
}

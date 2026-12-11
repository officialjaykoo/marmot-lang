// A2 (Opinionated framework): scenario 6 general-purpose tool with Zod validation and Drizzle ORM.
import { Database } from "bun:sqlite";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { dirname, isAbsolute, relative, resolve, sep } from "node:path";
import { type BunSQLiteDatabase, drizzle } from "drizzle-orm/bun-sqlite";
import { integer, sqliteTable, text } from "drizzle-orm/sqlite-core";
import { z } from "zod";

export const artifactsTable = sqliteTable("artifacts", {
  id: text("id")
    .primaryKey()
    .$defaultFn(() => crypto.randomUUID()),
  slug: text("slug").notNull(),
  name: text("name").notNull(),
  version: text("version").notNull(),
  tag_count: integer("tag_count").notNull(),
  digest: text("digest").notNull(),
  created_at: text("created_at")
    .notNull()
    .$defaultFn(() => new Date().toISOString()),
});

export interface A2ToolDb {
  readonly orm: BunSQLiteDatabase;
  close(): void;
}

export function createA2ToolDb(filename = ":memory:"): A2ToolDb {
  const sqlite = new Database(filename);
  sqlite.run(`CREATE TABLE IF NOT EXISTS artifacts (
    id TEXT PRIMARY KEY NOT NULL, slug TEXT NOT NULL, name TEXT NOT NULL, version TEXT NOT NULL,
    tag_count INTEGER NOT NULL, digest TEXT NOT NULL, created_at TEXT NOT NULL)`);
  return { orm: drizzle(sqlite), close: () => sqlite.close() };
}

const ERROR_MESSAGES = {
  INVALID_VERSION: "Version must be semantic (x.y.z)",
  SPEC_NOT_FOUND: "Spec file not found in workspace",
} as const;

export class A2ToolError extends Error {
  readonly code: keyof typeof ERROR_MESSAGES;

  constructor(code: keyof typeof ERROR_MESSAGES) {
    super(ERROR_MESSAGES[code]);
    this.code = code;
  }
}

export const specInputSchema = z.object({
  name: z.string().min(1).max(64),
  version: z.string().min(5).max(32),
  tags: z.array(z.string()),
});
export type SpecInput = z.infer<typeof specInputSchema>;

export interface SpecSummary {
  slug: string;
  version: string;
  tag_count: number;
  digest: string;
}

const slugify = (s: string): string =>
  s
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");

const uniqueSorted = (items: readonly string[]): string[] =>
  [...new Set(items)].sort((a, b) => a.localeCompare(b));

export function validateAndHashSpec(input: {
  name: string;
  version: string;
  tags: string[];
}): SpecSummary {
  if (!/^\d+\.\d+\.\d+$/.test(input.version.trim())) {
    throw new A2ToolError("INVALID_VERSION");
  }
  const slug = slugify(input.name);
  const tags = uniqueSorted(
    input.tags.map((t) => t.trim().toLowerCase()).filter((t) => t.length > 0),
  );
  const digest = createHash("sha256")
    .update(`${slug}|${input.version}|${tags.join(",")}`, "utf8")
    .digest("hex");
  return { slug, version: input.version, tag_count: tags.length, digest };
}

function resolveInWorkspace(root: string, rel: string): string {
  const norm = rel.trim().replace(/\\/g, "/");
  if (
    !norm ||
    norm.startsWith("/") ||
    /^[A-Za-z]:/.test(norm) ||
    isAbsolute(rel) ||
    norm.split("/").includes("..")
  ) {
    throw new Error(`Path is outside the workspace: ${rel}`);
  }
  const absRoot = resolve(root);
  const abs = resolve(absRoot, norm);
  if (abs !== absRoot && !abs.startsWith(`${absRoot}${sep}`)) {
    throw new Error(`Path is outside the workspace: ${rel}`);
  }
  return abs;
}

const argsSchema = z.object({ spec_path: z.string().min(1) });
const flagsSchema = z.object({ out_dir: z.string().min(1).nullish() });

export interface CommandResult {
  exitCode: number;
  stdout: string;
  stderr: string;
}

const failure = (exitCode: number, code: string, message: string): CommandResult => ({
  exitCode,
  stdout: "",
  stderr: JSON.stringify({ error: { code, message } }),
});

export async function genArtifactCommand(
  db: A2ToolDb,
  workspaceDir: string,
  rawArgs: Record<string, unknown>,
  rawFlags: Record<string, unknown>,
): Promise<CommandResult> {
  const args = argsSchema.safeParse(rawArgs);
  const flags = flagsSchema.safeParse(rawFlags);
  if (!args.success || !flags.success) {
    const issues = [
      ...(args.success ? [] : args.error.issues),
      ...(flags.success ? [] : flags.error.issues),
    ];
    return failure(
      2,
      "INVALID_ARGUMENTS",
      issues.map((i) => `${i.path.join(".")}: ${i.message}`).join("; "),
    );
  }

  try {
    const specAbs = resolveInWorkspace(workspaceDir, args.data.spec_path);
    if (!existsSync(specAbs) || !statSync(specAbs).isFile()) {
      throw new A2ToolError("SPEC_NOT_FOUND");
    }
    const spec = specInputSchema.parse(JSON.parse(readFileSync(specAbs, "utf8")));
    const summary = validateAndHashSpec(spec);

    const tagLines = uniqueSorted(spec.tags).map((t) => `- \`${t}\``);
    const markdown = `# ${spec.name} (${spec.version})\n\nDigest: ${summary.digest}\n\n${tagLines.join("\n")}\n`;
    const outAbs = resolveInWorkspace(
      workspaceDir,
      `${flags.data.out_dir ?? "dist"}/${summary.slug}.md`,
    );
    mkdirSync(dirname(outAbs), { recursive: true });
    writeFileSync(outAbs, markdown, "utf8");

    await db.orm.insert(artifactsTable).values({
      slug: summary.slug,
      name: spec.name,
      version: summary.version,
      tag_count: summary.tag_count,
      digest: summary.digest,
    });

    const output = {
      output_path: relative(resolve(workspaceDir), outAbs).replace(/\\/g, "/"),
      digest: summary.digest,
    };
    return { exitCode: 0, stdout: JSON.stringify(output), stderr: "" };
  } catch (err) {
    if (err instanceof A2ToolError) {
      return failure(1, err.code, err.message);
    }
    return failure(1, "INTERNAL_ERROR", err instanceof Error ? err.message : String(err));
  }
}

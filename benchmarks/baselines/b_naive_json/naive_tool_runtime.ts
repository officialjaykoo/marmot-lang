// B (Naive JSON spec): a plain JSON description of scenario 6 interpreted by a generic runtime.
// No semantic verifier: the spec is only shape-checked with Zod when loaded.
import { Database } from "bun:sqlite";
import { createHash, randomUUID } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { dirname, isAbsolute, relative, resolve, sep } from "node:path";
import { z } from "zod";

const SPEC_FILE = resolve(
  process.cwd(),
  "benchmarks/baselines/b_naive_json/specs/scenario6_general_tool.json",
);

const toolSpecSchema = z.object({
  name: z.string(),
  errors: z.record(z.string(), z.string()),
  versionPattern: z.string(),
  digestFields: z.array(z.enum(["slug", "version", "tags"])),
  digestSeparator: z.string(),
  tagSeparator: z.string(),
  defaultOutDir: z.string(),
  outputExtension: z.string(),
  markdownTemplate: z.string(),
  tagLineTemplate: z.string(),
  table: z.string().regex(/^[a-z_]+$/),
});
type ToolSpec = z.infer<typeof toolSpecSchema>;

class NaiveToolError extends Error {
  readonly code: string;

  constructor(spec: ToolSpec, code: string) {
    super(spec.errors[code] ?? code);
    this.code = code;
  }
}

function fill(template: string, values: Record<string, string>): string {
  return template.replace(/\{([a-z_]+)\}/g, (_, key: string) => values[key] ?? "");
}

function sortedUnique(items: readonly string[]): string[] {
  return [...new Set(items)].sort((a, b) => a.localeCompare(b));
}

function inWorkspace(root: string, rel: string): string {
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

export interface NaiveToolRuntime {
  hashSpec(input: { name: string; version: string; tags: string[] }): {
    slug: string;
    version: string;
    tag_count: number;
    digest: string;
  };
  genArtifact(
    args: Record<string, unknown>,
    flags: Record<string, unknown>,
  ): { exitCode: number; stdout: string; stderr: string };
  rows(): { slug: string; name: string; version: string; tag_count: number; digest: string }[];
  isDomainError(err: unknown): err is { code: string };
  close(): void;
}

export function createBNaiveToolRuntime(workspaceDir: string): NaiveToolRuntime {
  const spec = toolSpecSchema.parse(JSON.parse(readFileSync(SPEC_FILE, "utf8")));
  const db = new Database(":memory:");
  db.run(
    `CREATE TABLE ${spec.table} (id TEXT PRIMARY KEY, slug TEXT, name TEXT, version TEXT, tag_count INTEGER, digest TEXT, created_at TEXT)`,
  );
  const versionRe = new RegExp(spec.versionPattern);

  const hashSpec: NaiveToolRuntime["hashSpec"] = (input) => {
    if (!versionRe.test(input.version.trim())) {
      throw new NaiveToolError(spec, "INVALID_VERSION");
    }
    const slug = input.name
      .trim()
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "-")
      .replace(/^-+|-+$/g, "");
    const tags = sortedUnique(
      input.tags.map((t) => t.trim().toLowerCase()).filter((t) => t.length > 0),
    );
    const parts: Record<string, string> = {
      slug,
      version: input.version,
      tags: tags.join(spec.tagSeparator),
    };
    const digest = createHash("sha256")
      .update(spec.digestFields.map((f) => parts[f] ?? "").join(spec.digestSeparator), "utf8")
      .digest("hex");
    return { slug, version: input.version, tag_count: tags.length, digest };
  };

  const fail = (exitCode: number, code: string, message: string) => ({
    exitCode,
    stdout: "",
    stderr: JSON.stringify({ error: { code, message } }),
  });

  return {
    hashSpec,
    genArtifact(args, flags) {
      const specPath = args.spec_path;
      const outDir = flags.out_dir ?? spec.defaultOutDir;
      if (typeof specPath !== "string" || specPath.length === 0 || typeof outDir !== "string") {
        return fail(2, "INVALID_ARGUMENTS", "spec_path: Required");
      }
      try {
        const abs = inWorkspace(workspaceDir, specPath);
        if (!existsSync(abs) || !statSync(abs).isFile()) {
          throw new NaiveToolError(spec, "SPEC_NOT_FOUND");
        }
        const doc = z
          .object({
            name: z.string().min(1),
            version: z.string().min(1),
            tags: z.array(z.string()),
          })
          .parse(JSON.parse(readFileSync(abs, "utf8")));
        const summary = hashSpec(doc);
        const tagLines = sortedUnique(doc.tags)
          .map((tag) => fill(spec.tagLineTemplate, { tag }))
          .join("\n");
        const markdown = fill(spec.markdownTemplate, {
          name: doc.name,
          version: doc.version,
          digest: summary.digest,
          tag_lines: tagLines,
        });
        const outAbs = inWorkspace(
          workspaceDir,
          `${outDir}/${summary.slug}${spec.outputExtension}`,
        );
        mkdirSync(dirname(outAbs), { recursive: true });
        writeFileSync(outAbs, markdown, "utf8");
        db.query(`INSERT INTO ${spec.table} VALUES (?, ?, ?, ?, ?, ?, ?)`).run(
          randomUUID(),
          summary.slug,
          doc.name,
          summary.version,
          summary.tag_count,
          summary.digest,
          new Date().toISOString(),
        );
        const outputPath = relative(resolve(workspaceDir), outAbs).replace(/\\/g, "/");
        return {
          exitCode: 0,
          stdout: JSON.stringify({ output_path: outputPath, digest: summary.digest }),
          stderr: "",
        };
      } catch (err) {
        if (err instanceof NaiveToolError) {
          return fail(1, err.code, err.message);
        }
        return fail(1, "INTERNAL_ERROR", err instanceof Error ? err.message : String(err));
      }
    },
    rows() {
      return db
        .query<
          { slug: string; name: string; version: string; tag_count: number; digest: string },
          []
        >(`SELECT slug, name, version, tag_count, digest FROM ${spec.table} ORDER BY rowid`)
        .all();
    },
    isDomainError(err): err is { code: string } {
      return err instanceof NaiveToolError;
    },
    close() {
      db.close();
    },
  };
}

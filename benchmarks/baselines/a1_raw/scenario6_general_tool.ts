// A1 (Raw TypeScript): scenario 6 general-purpose tool with node:fs, node:crypto, and bun:sqlite only.
import { Database } from "bun:sqlite";
import { createHash, randomUUID } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { dirname, isAbsolute, relative, resolve, sep } from "node:path";

export interface A1SpecSummary {
  slug: string;
  version: string;
  tag_count: number;
  digest: string;
}

export interface A1RunResult {
  exitCode: number;
  stdout: string;
  stderr: string;
}

const ERRORS: Record<string, string> = {
  INVALID_VERSION: "Version must be semantic (x.y.z)",
  SPEC_NOT_FOUND: "Spec file not found in workspace",
};

export class A1ToolError extends Error {
  constructor(readonly code: string) {
    super(ERRORS[code] ?? code);
  }
}

function fail(exitCode: number, code: string, message: string): A1RunResult {
  return { exitCode, stdout: "", stderr: JSON.stringify({ error: { code, message } }) };
}

function slugify(s: string): string {
  return s
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "");
}

function uniqueSorted(items: string[]): string[] {
  return Array.from(new Set(items)).sort((a, b) => a.localeCompare(b));
}

export function a1HashSpec(name: string, version: string, tags: string[]): A1SpecSummary {
  if (!/^\d+\.\d+\.\d+$/.test(version.trim())) {
    throw new A1ToolError("INVALID_VERSION");
  }
  const slug = slugify(name);
  const cleanTags = uniqueSorted(
    tags.filter((t) => t.trim().length > 0).map((t) => t.trim().toLowerCase()),
  );
  const digest = createHash("sha256")
    .update([slug, version, cleanTags.join(",")].join("|"), "utf8")
    .digest("hex");
  return { slug, version, tag_count: cleanTags.length, digest };
}

function jailed(root: string, rel: string): string {
  const norm = rel.trim().replace(/\\/g, "/");
  if (norm.length === 0 || norm.startsWith("/") || /^[A-Za-z]:/.test(norm) || isAbsolute(rel)) {
    throw new Error(`Path must be relative to the workspace: ${rel}`);
  }
  if (norm.split("/").includes("..")) {
    throw new Error(`Path traversal rejected: ${rel}`);
  }
  const absRoot = resolve(root);
  const target = resolve(absRoot, norm);
  if (target !== absRoot && !target.startsWith(`${absRoot}${sep}`)) {
    throw new Error(`Path escapes workspace: ${rel}`);
  }
  return target;
}

export function createA1ArtifactDb(filename = ":memory:"): Database {
  const db = new Database(filename);
  db.run(`CREATE TABLE IF NOT EXISTS artifacts (
    id TEXT PRIMARY KEY NOT NULL,
    slug TEXT NOT NULL,
    name TEXT NOT NULL,
    version TEXT NOT NULL,
    tag_count INTEGER NOT NULL,
    digest TEXT NOT NULL,
    created_at TEXT NOT NULL
  )`);
  db.run("CREATE INDEX IF NOT EXISTS idx_artifacts_slug ON artifacts (slug)");
  return db;
}

function isStringArray(v: unknown): v is string[] {
  return Array.isArray(v) && v.every((x) => typeof x === "string");
}

export function a1GenArtifact(
  db: Database,
  workspaceDir: string,
  args: Record<string, unknown>,
  flags: Record<string, unknown>,
): A1RunResult {
  const specPath = args.spec_path;
  if (typeof specPath !== "string" || specPath.length === 0) {
    return fail(2, "INVALID_ARGUMENTS", "spec_path: Required");
  }
  const outDirRaw = flags.out_dir;
  if (
    outDirRaw !== undefined &&
    outDirRaw !== null &&
    (typeof outDirRaw !== "string" || outDirRaw.length === 0)
  ) {
    return fail(2, "INVALID_ARGUMENTS", "out_dir: Expected a non-empty string");
  }
  const outDir = typeof outDirRaw === "string" ? outDirRaw : "dist";

  try {
    const specAbs = jailed(workspaceDir, specPath);
    if (!existsSync(specAbs) || !statSync(specAbs).isFile()) {
      throw new A1ToolError("SPEC_NOT_FOUND");
    }
    const raw: unknown = JSON.parse(readFileSync(specAbs, "utf8"));
    if (typeof raw !== "object" || raw === null) {
      throw new Error("Spec must be a JSON object");
    }
    const spec = raw as Record<string, unknown>;
    const { name, version, tags } = spec;
    if (
      typeof name !== "string" ||
      name.length < 1 ||
      name.length > 64 ||
      typeof version !== "string" ||
      version.length < 5 ||
      version.length > 32 ||
      !isStringArray(tags)
    ) {
      throw new Error("Spec does not match {name, version, tags}");
    }

    const summary = a1HashSpec(name, version, tags);
    const tagLines = uniqueSorted(tags).map((t) => `- \`${t}\``);
    const markdown = `# ${name} (${version})\n\nDigest: ${summary.digest}\n\n${tagLines.join("\n")}\n`;

    const outRel = `${outDir}/${summary.slug}.md`;
    const outAbs = jailed(workspaceDir, outRel);
    mkdirSync(dirname(outAbs), { recursive: true });
    writeFileSync(outAbs, markdown, "utf8");

    db.query(
      "INSERT INTO artifacts (id, slug, name, version, tag_count, digest, created_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
    ).run(
      randomUUID(),
      summary.slug,
      name,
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
    if (err instanceof A1ToolError) {
      return fail(1, err.code, err.message);
    }
    return fail(1, "INTERNAL_ERROR", err instanceof Error ? err.message : String(err));
  }
}

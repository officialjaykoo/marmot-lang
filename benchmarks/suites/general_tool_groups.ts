import { cpSync, mkdirSync, rmSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { buildProject } from "../../src/transpiler/index.ts";
import {
  A1ToolError,
  a1GenArtifact,
  a1HashSpec,
  createA1ArtifactDb,
} from "../baselines/a1_raw/scenario6_general_tool.ts";
import {
  A2ToolError,
  artifactsTable,
  createA2ToolDb,
  genArtifactCommand,
  validateAndHashSpec,
} from "../baselines/a2_framework/scenario6/general_tool.ts";
import { createBNaiveToolRuntime } from "../baselines/b_naive_json/naive_tool_runtime.ts";
import type {
  ArtifactRow,
  GeneralToolGroup,
  GeneralToolInstance,
} from "./general_tool_contract.ts";

function pickRow(row: Record<string, unknown>): ArtifactRow {
  return {
    slug: String(row.slug),
    name: String(row.name),
    version: String(row.version),
    tag_count: Number(row.tag_count),
    digest: String(row.digest),
  };
}

const createA1: GeneralToolGroup["create"] = async (ws) => {
  const db = createA1ArtifactDb();
  return {
    async hashSpec(input) {
      try {
        return { ok: true, value: a1HashSpec(input.name, input.version, input.tags) };
      } catch (err) {
        if (err instanceof A1ToolError) {
          return { ok: false, code: err.code };
        }
        throw err;
      }
    },
    async genArtifact(args, flags) {
      return a1GenArtifact(db, ws, args, flags);
    },
    async artifactRows() {
      return db
        .query<Record<string, unknown>, []>("SELECT * FROM artifacts ORDER BY rowid")
        .all()
        .map(pickRow);
    },
    close: () => db.close(),
  };
};

const createA2: GeneralToolGroup["create"] = async (ws) => {
  const db = createA2ToolDb();
  return {
    async hashSpec(input) {
      try {
        return { ok: true, value: validateAndHashSpec(input) };
      } catch (err) {
        if (err instanceof A2ToolError) {
          return { ok: false, code: err.code };
        }
        throw err;
      }
    },
    genArtifact: (args, flags) => genArtifactCommand(db, ws, args, flags),
    async artifactRows() {
      return (await db.orm.select().from(artifactsTable)).map(pickRow);
    },
    close: () => db.close(),
  };
};

const createB: GeneralToolGroup["create"] = async (ws) => {
  const rt = createBNaiveToolRuntime(ws);
  return {
    async hashSpec(input) {
      try {
        return { ok: true, value: rt.hashSpec(input) };
      } catch (err) {
        if (rt.isDomainError(err)) {
          return { ok: false, code: err.code };
        }
        throw err;
      }
    },
    async genArtifact(args, flags) {
      return rt.genArtifact(args, flags);
    },
    async artifactRows() {
      return rt.rows().map((r) => pickRow({ ...r }));
    },
    close: () => rt.close(),
  };
};

// --- C: MarmotLang. The IR in fixtures/scenario11_general_purpose is built once, then imported. ---

interface GeneratedDb {
  readonly orm: {
    select(): { from(table: unknown): Promise<Record<string, unknown>[]> };
  };
  close(): void;
}

interface GeneratedCommandResult {
  readonly exitCode: number;
  readonly stdout: string;
  readonly stderr?: string;
}

interface GeneratedDeps {
  db: GeneratedDb;
  env: Record<string, unknown>;
  fetchImpl: typeof fetch;
}

interface GeneratedLibrary {
  createSqliteDatabase(filename?: string): GeneratedDb;
  loadEnv(src: Record<string, string>): Record<string, unknown>;
  MmxDomainError: new (...a: never[]) => Error & { code: string };
  fns: {
    validate_and_hash_spec(
      deps: GeneratedDeps & { args: { name: string; version: string; tags: string[] } },
    ): Promise<{ slug: string; version: string; tag_count: number; digest: string }>;
  };
  commands: {
    gen_artifact(
      deps: GeneratedDeps & { args: Record<string, unknown>; flags: Record<string, unknown> },
    ): Promise<GeneratedCommandResult>;
  };
}

export const C_IR_FILES = [
  "fixtures/scenario11_general_purpose/ir/models/workspace.mmx.json",
  "fixtures/scenario11_general_purpose/ir/fns/validate_and_hash_spec.mmx.json",
  "fixtures/scenario11_general_purpose/ir/commands/gen_artifact.mmx.json",
] as const;

let cLibrary: Promise<{ lib: GeneratedLibrary; artifacts: unknown }> | undefined;

async function loadCLibrary(): Promise<{ lib: GeneratedLibrary; artifacts: unknown }> {
  const workDir = resolve(process.cwd(), ".mmx-tmp/bench6-c");
  rmSync(workDir, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
  mkdirSync(workDir, { recursive: true });
  cpSync(resolve(process.cwd(), "fixtures/scenario11_general_purpose"), workDir, {
    recursive: true,
  });
  const res = await buildProject(workDir);
  if (res.exitCode !== 0) {
    throw new Error(`C group build failed: exitCode=${res.exitCode} ${res.errorMessage ?? ""}`);
  }
  const lib = (await import(
    pathToFileURL(resolve(workDir, "generated/index.ts")).href
  )) as GeneratedLibrary;
  const schemaMod = (await import(
    pathToFileURL(resolve(workDir, "generated/db/schema.ts")).href
  )) as { sqliteSchema: { artifacts: unknown } };
  return { lib, artifacts: schemaMod.sqliteSchema.artifacts };
}

const createC: GeneralToolGroup["create"] = async (ws) => {
  cLibrary ??= loadCLibrary();
  const { lib, artifacts } = await cLibrary;
  const db = lib.createSqliteDatabase(":memory:");
  const env = lib.loadEnv({ DATABASE_URL: "sqlite://:memory:", WORKSPACE_DIR: ws });
  const instance: GeneralToolInstance = {
    async hashSpec(input) {
      try {
        const value = await lib.fns.validate_and_hash_spec({
          db,
          env,
          fetchImpl: fetch,
          args: input,
        });
        return { ok: true, value };
      } catch (err) {
        if (err instanceof lib.MmxDomainError) {
          return { ok: false, code: err.code };
        }
        throw err;
      }
    },
    async genArtifact(args, flags) {
      const res = await lib.commands.gen_artifact({ db, env, fetchImpl: fetch, args, flags });
      return { exitCode: res.exitCode, stdout: res.stdout, stderr: res.stderr ?? "" };
    },
    async artifactRows() {
      return (await db.orm.select().from(artifacts)).map(pickRow);
    },
    close: () => db.close(),
  };
  return instance;
};

export const GENERAL_TOOL_GROUPS: readonly GeneralToolGroup[] = [
  {
    id: "A1",
    label: "Raw TypeScript",
    create: createA1,
    sourceFiles: ["benchmarks/baselines/a1_raw/scenario6_general_tool.ts"],
  },
  {
    id: "A2",
    label: "Zod + Drizzle framework",
    create: createA2,
    sourceFiles: ["benchmarks/baselines/a2_framework/scenario6/general_tool.ts"],
  },
  {
    id: "B",
    label: "Naive JSON spec",
    create: createB,
    // The interpreter is written for this scenario only, so it counts as authored code too.
    sourceFiles: [
      "benchmarks/baselines/b_naive_json/specs/scenario6_general_tool.json",
      "benchmarks/baselines/b_naive_json/naive_tool_runtime.ts",
    ],
  },
  { id: "C", label: "MarmotLang MMX-IR", create: createC, sourceFiles: C_IR_FILES },
];

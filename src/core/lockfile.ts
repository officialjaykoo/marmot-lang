import { createHash } from "node:crypto";
import { compareCodePoints } from "../ir/ordering.ts";
import { SCHEMA_VERSION } from "../ir/schema.ts";
import { normalizePosixPath } from "./paths.ts";
import { MMX_VERSION } from "./version.ts";

export interface MmxLockfile {
  mmx_version: string;
  schema_version: string;
  template_hash: string;
  target_versions: {
    bun: string;
    hono: string;
    "drizzle-orm": string;
    zod: string;
    biome: string;
  };
  ir_hashes: Record<string, string>;
}

const TEMPLATE_SIGNATURE = "mmx-transpiler-templates-v0.1.0:hono+drizzle+zod+biome";

export function computeTemplateHash(): string {
  return createHash("sha256").update(TEMPLATE_SIGNATURE).digest("hex");
}

function sha256NormalizedText(text: string): string {
  const normalized = text.replace(/\r\n/g, "\n");
  return createHash("sha256").update(normalized, "utf8").digest("hex");
}

/** Expected lockfile for the given IR texts (path -> text); paths without text are skipped. */
export function computeLockfileFromTexts(
  irPaths: readonly string[],
  irTexts: ReadonlyMap<string, string>,
): MmxLockfile {
  const sortedPaths = [...irPaths].map((p) => normalizePosixPath(p)).sort(compareCodePoints);
  const irHashes: Record<string, string> = {};

  for (const relPath of sortedPaths) {
    const content = irTexts.get(relPath);
    if (content !== undefined) {
      irHashes[relPath] = sha256NormalizedText(content);
    }
  }

  return {
    mmx_version: MMX_VERSION,
    schema_version: SCHEMA_VERSION,
    template_hash: computeTemplateHash(),
    target_versions: {
      bun: "1.x",
      hono: "^4.7.0",
      "drizzle-orm": "^0.41.0",
      zod: "^3.24.2",
      biome: "^1.9.4",
    },
    ir_hashes: irHashes,
  };
}

/** Parses mmx.lock.json text; `null` when absent or not valid JSON. */
export function parseLockfileText(text: string | undefined): MmxLockfile | null {
  if (text === undefined) {
    return null;
  }
  try {
    return JSON.parse(text) as MmxLockfile;
  } catch {
    return null;
  }
}

export function serializeLockfile(lockfile: MmxLockfile): string {
  return `${JSON.stringify(lockfile, null, 2)}\n`;
}

export function checkLockfile(
  existing: MmxLockfile | null,
  expected: MmxLockfile,
  checkIrHashes: boolean,
): { ok: boolean; reason?: string } {
  if (!existing) {
    if (checkIrHashes) {
      return { ok: false, reason: "mmx.lock.json is missing under --frozen-lockfile." };
    }
    return { ok: true };
  }
  if (existing.mmx_version !== expected.mmx_version) {
    return {
      ok: false,
      reason: `mmx_version mismatch: lockfile has '${existing.mmx_version}', expected '${expected.mmx_version}'.`,
    };
  }
  if (existing.schema_version !== expected.schema_version) {
    return {
      ok: false,
      reason: `schema_version mismatch: lockfile has '${existing.schema_version}', expected '${expected.schema_version}'.`,
    };
  }
  if (existing.template_hash !== expected.template_hash) {
    return {
      ok: false,
      reason: `template_hash mismatch: lockfile has '${existing.template_hash}', expected '${expected.template_hash}'.`,
    };
  }
  if (checkIrHashes) {
    const existingJson = JSON.stringify(existing.ir_hashes);
    const expectedJson = JSON.stringify(expected.ir_hashes);
    if (existingJson !== expectedJson) {
      return {
        ok: false,
        reason: "ir_hashes mismatch between mmx.lock.json and current .mmx.json files.",
      };
    }
  }
  return { ok: true };
}

import { describe, expect, test } from "bun:test";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  computeLockfileData,
  verifyLockfileMatches,
  writeLockfile,
} from "../../src/transpiler/lockfile.ts";

describe("mmx.lock.json deterministic lockfile", () => {
  test("computes identical hashes across repeated runs and detects drift", () => {
    const dir = mkdtempSync(join(tmpdir(), "mmx-lock-"));
    try {
      mkdirSync(join(dir, "ir/models"), { recursive: true });
      writeFileSync(
        join(dir, "ir/models/a.mmx.json"),
        '{\n  "schema_version": "0.1",\n  "kind": "model",\n  "domain": "alpha"\n}\n',
        "utf8",
      );

      const lock1 = computeLockfileData(dir, ["ir/models/a.mmx.json"]);
      const lock2 = computeLockfileData(dir, ["ir/models/a.mmx.json"]);
      expect(lock1).toEqual(lock2);

      writeLockfile(dir, lock1);
      expect(verifyLockfileMatches(dir, lock2, true).ok).toBe(true);

      // Drift on IR change in frozen mode
      writeFileSync(
        join(dir, "ir/models/a.mmx.json"),
        '{\n  "schema_version": "0.1",\n  "kind": "model",\n  "domain": "beta"\n}\n',
        "utf8",
      );
      const lock3 = computeLockfileData(dir, ["ir/models/a.mmx.json"]);
      const drift = verifyLockfileMatches(dir, lock3, true);
      expect(drift.ok).toBe(false);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});

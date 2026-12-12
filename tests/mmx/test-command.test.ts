// `mmx test`: runs test functions, reports each failing check at its source line.
import { expect, test } from "bun:test";
import { writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { MMX_BIN } from "../../benchmarks/ai-authoring/harness/adapter-mmx.ts";
import {
  REPO_ROOT,
  TMP_ROOT,
  resetDir,
  runProc,
} from "../../benchmarks/ai-authoring/harness/util.ts";

const DIR = resolve(TMP_ROOT, "mmx-test-command");

test("mmx test reports passes, failing checks with locations, and runtime stops", async () => {
  resetDir(DIR);
  writeFileSync(
    resolve(DIR, "math.mmx.ts"),
    "export function add(a: int, b: int): int {\n  return a + b;\n}\n",
  );
  writeFileSync(
    resolve(DIR, "math.test.mmx.ts"),
    `import { add } from "./math.mmx.ts";
function testAdd(): Check[] {
  return [assertEqual(add(1, 2), 3)];
}
function testWrong(): Check[] {
  return [assertEqual(add(1, 2), 3), assertEqual(add(2, 2), 5)];
}
function testStop(): Check[] {
  return [assertEqual(add(9007199254740991, 1), 0)];
}
`,
  );
  const res = await runProc([MMX_BIN, "test", DIR], REPO_ROOT);
  const lines = res.stdout.split("\n").map((l) => l.trim());
  expect(lines).toContain("통과  testAdd");
  expect(lines).toContain("실패  testWrong");
  expect(
    lines.some((l) => /math\.test\.mmx\.ts:6:38 {2}assertEqual: 기대 5, 실제 4$/.test(l)),
  ).toBe(true);
  expect(lines).toContain("실패  testStop");
  expect(lines.some((l) => l.startsWith("실행 중 멈춤:"))).toBe(true);
  expect(lines).toContain("결과: 통과 1 · 실패 2 · 컴파일 실패 파일 0");
  expect(res.exitCode).toBe(1);
}, 60_000);

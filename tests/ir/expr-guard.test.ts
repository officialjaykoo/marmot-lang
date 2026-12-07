import { describe, expect, test } from "bun:test";
import { validateExpr } from "../../src/ir/expr-guard.ts";

describe("MMX-IR expr-guard", () => {
  test("allows valid restricted TypeScript expressions", () => {
    const validExprs = [
      "input.body.from_account_id !== input.body.to_account_id",
      "dec.gte(steps.lock_from.balance, input.body.amount)",
      "dec.sub(steps.lock_from.balance, input.body.amount)",
      "steps.fetch_all.credit.data.score ?? 0",
      "input.body.amount > 0 ? 'ok' : 'bad'",
      "steps.items.map(x => x.id).length > 0",
      "'semi;inside;string'",
    ];

    for (const expr of validExprs) {
      const res = validateExpr(expr);
      expect(res.ok).toBe(true);
    }
  });

  test("rejects forbidden statements, assignments, and globals", () => {
    const invalidExprs = [
      "input.a = 1",
      "input.a += 1",
      "input.a; process.exit(1)",
      "await fetch('https://evil.test')",
      "eval('1+1')",
      "new Date()",
      "import('node:fs')",
      "require('fs')",
      "Bun.file('/etc/passwd')",
      "globalThis.foo",
      "() => { return 1; }",
      "function() { return 1; }",
      "new Function('return 1')",
    ];

    for (const expr of invalidExprs) {
      const res = validateExpr(expr);
      expect(res.ok).toBe(false);
    }
  });
});

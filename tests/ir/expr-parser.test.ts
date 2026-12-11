import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import * as ts from "typescript";
import { validateExpr } from "../../src/ir/expr-guard.ts";
import { type RpnNode, parseExpr } from "../../src/ir/expr-parser.ts";

// S1.0 (docs/spec/06-self-hosting.md): the expression grammar of 01 2.2, parsed without recursion.

function rpnOf(expr: string): RpnNode[] {
  const { parsed, error } = parseExpr(expr);
  expect(error).toBeUndefined();
  return parsed?.rpn ?? [];
}

function syntaxErrorOf(expr: string): string {
  const res = validateExpr(expr);
  expect(res.ok).toBe(false);
  return res.reason ?? "";
}

describe("expression grammar (S1.0)", () => {
  test("precedence and associativity follow the 01 2.2 table", () => {
    expect(rpnOf("a + b * c").map((n) => (n.k === "binary" ? n.op : n.k))).toEqual([
      "ident",
      "ident",
      "ident",
      "*",
      "+",
    ]);
    expect(rpnOf("a - b - c").map((n) => (n.k === "binary" ? n.op : n.k))).toEqual([
      "ident",
      "ident",
      "-",
      "ident",
      "-",
    ]);
    expect(rpnOf("a ? b : c ? d : e").filter((n) => n.k === "cond")).toHaveLength(2);
    expect(rpnOf("!a.b(c)[0]").map((n) => n.k)).toEqual([
      "ident",
      "member",
      "ident",
      "call",
      "num",
      "index",
      "unary",
    ]);
  });

  test("accepts the expression forms used by the fixtures", () => {
    for (const expr of [
      "input.body.from_account_id !== input.body.to_account_id",
      "dec.gte(steps.lock_from.balance, input.body.amount)",
      "steps.get_policy?.min_client_version ?? (input.body.client_type === 'pc' ? '0.3.6' : '0.3.0')",
      "input.headers['x-webhook-signature']",
      "str.join(['- `', tag, '`'], '')",
      "`Bearer ${env.LLM_API_KEY}`",
      "steps.items.map(x => x.id).length > 0",
      "steps.items.reduce((acc, x) => acc + x, 0)",
      "-1",
      "[]",
      "f()",
    ]) {
      expect(validateExpr(expr)).toMatchObject({ ok: true });
    }
  });

  test("malformed expressions are syntax errors", () => {
    expect(syntaxErrorOf("input.body.a ===")).toBe(
      "Syntax error in expression at position 17: expression ends after '==='",
    );
    expect(syntaxErrorOf("a b")).toContain("missing operator before 'b'");
    expect(syntaxErrorOf("(a")).toContain("unclosed '('");
    expect(syntaxErrorOf("a)")).toContain("unmatched ')'");
    expect(syntaxErrorOf("a ? b")).toContain("'?' without ':'");
    expect(syntaxErrorOf("a : b")).toContain("':' without '?'");
    expect(syntaxErrorOf("[1,]")).toContain("trailing ','");
    expect(syntaxErrorOf("f(1,)")).toContain("trailing ','");
    expect(syntaxErrorOf("a ** b")).toContain("'**' is not allowed here");
    expect(syntaxErrorOf("'abc")).toContain("unterminated string literal");
    expect(syntaxErrorOf("`a ${`b`}`")).toContain("nested template literals are not allowed");
    expect(syntaxErrorOf("x => x")).toContain("an arrow function can only be a call argument");
    expect(syntaxErrorOf("a ?? b || c")).toContain("'??' cannot be mixed");
    expect(validateExpr("(a ?? b) || c").ok).toBe(true);
    expect(syntaxErrorOf("a.")).toContain("expected a property name after '.'");
    expect(syntaxErrorOf("a # b")).toContain("'#' is not allowed here");
  });

  test("forbidden tokens keep their messages and are found inside template interpolations", () => {
    expect(syntaxErrorOf("a; b")).toBe("Forbidden token ';' in expression");
    expect(syntaxErrorOf("input.a = 1")).toBe("Assignment operator '=' is forbidden in expression");
    expect(syntaxErrorOf("`x ${eval(1)}`")).toBe("Forbidden identifier 'eval' in expression");
    expect(validateExpr("steps.x.delete").ok).toBe(true);
  });

  test("arrow parameters are bound inside the arrow body only", () => {
    const idents = rpnOf("steps.a.map(steps => steps.x) && steps.b").filter(
      (n): n is Extract<RpnNode, { k: "ident" }> => n.k === "ident",
    );
    expect(idents.map((n) => [n.name, n.bound])).toEqual([
      ["steps", false],
      ["steps", true],
      ["steps", false],
    ]);
  });

  test("the tokenizer and parser contain no recursive function", () => {
    const file = resolve(import.meta.dir, "../../src/ir/expr-parser.ts");
    const sf = ts.createSourceFile(file, readFileSync(file, "utf8"), ts.ScriptTarget.Latest, true);
    const recursive: string[] = [];
    const visitFunction = (name: string, body: ts.Node): void => {
      const scan = (node: ts.Node): void => {
        if (
          ts.isCallExpression(node) &&
          ts.isIdentifier(node.expression) &&
          node.expression.text === name
        ) {
          recursive.push(name);
        }
        ts.forEachChild(node, scan);
      };
      scan(body);
    };
    const collect = (node: ts.Node): void => {
      if (ts.isFunctionDeclaration(node) && node.name && node.body) {
        visitFunction(node.name.text, node.body);
      } else if (
        ts.isVariableDeclaration(node) &&
        ts.isIdentifier(node.name) &&
        node.initializer &&
        (ts.isArrowFunction(node.initializer) || ts.isFunctionExpression(node.initializer))
      ) {
        visitFunction(node.name.text, node.initializer.body);
      }
      ts.forEachChild(node, collect);
    };
    collect(sf);
    expect(recursive).toEqual([]);
  });
});

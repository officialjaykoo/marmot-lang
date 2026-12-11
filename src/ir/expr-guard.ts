import { parseExpr, tokenizeAll } from "./expr-parser.ts";

export interface ExprValidationResult {
  ok: boolean;
  reason?: string;
  token?: string;
  referencedSteps: string[];
  referencedInputs: string[];
  usesDecimalHelper: boolean;
}

const FORBIDDEN_IDENTIFIERS = new Set([
  "new",
  "await",
  "async",
  "import",
  "require",
  "process",
  "globalThis",
  "global",
  "window",
  "eval",
  "Function",
  "fetch",
  "Bun",
  "Reflect",
  "Proxy",
  "setTimeout",
  "setInterval",
  "setImmediate",
  "while",
  "for",
  "do",
  "if",
  "else",
  "switch",
  "case",
  "try",
  "catch",
  "finally",
  "throw",
  "return",
  "class",
  "function",
  "var",
  "let",
  "const",
  "delete",
  "void",
]);

const FORBIDDEN_PUNCTUATION_SEQUENCES = [
  ";",
  "{",
  "}",
  "+=",
  "-=",
  "*=",
  "/=",
  "%=",
  "??=",
  "&&=",
  "||=",
  "++",
  "--",
];

function failure(reason: string, token?: string): ExprValidationResult {
  const result: ExprValidationResult = {
    ok: false,
    reason,
    referencedSteps: [],
    referencedInputs: [],
    usesDecimalHelper: false,
  };
  if (token !== undefined) {
    result.token = token;
  }
  return result;
}

/**
 * Checks one expression against the grammar of 01 2.2 (docs/spec/06-self-hosting.md S1.0).
 * Forbidden tokens and identifiers are reported first, with the same messages as before the
 * formal grammar; anything else the grammar rejects is a syntax error. All are MMX-E007.
 */
export function validateExpr(expr: string): ExprValidationResult {
  if (expr.trim().length === 0) {
    return failure("Expression cannot be empty");
  }

  const lexed = tokenizeAll(expr);
  const puncts = new Set(lexed.tokens.filter((t) => t.kind === "punct").map((t) => t.text));
  for (const seq of FORBIDDEN_PUNCTUATION_SEQUENCES) {
    if (puncts.has(seq)) {
      return failure(`Forbidden token '${seq}' in expression`, seq);
    }
  }
  if (puncts.has("=")) {
    return failure("Assignment operator '=' is forbidden in expression", "=");
  }
  for (let i = 0; i < lexed.tokens.length; i += 1) {
    const tok = lexed.tokens[i];
    const prev = i > 0 ? lexed.tokens[i - 1] : undefined;
    const afterDot = prev?.kind === "punct" && (prev.text === "." || prev.text === "?.");
    if (tok?.kind === "ident" && !afterDot && FORBIDDEN_IDENTIFIERS.has(tok.text)) {
      return failure(`Forbidden identifier '${tok.text}' in expression`, tok.text);
    }
  }

  const { parsed, error } = parseExpr(expr);
  if (!parsed) {
    return failure(error?.message ?? "Syntax error in expression", error?.token ?? "");
  }

  const referencedSteps = new Set<string>();
  const referencedInputs = new Set<string>();
  let usesDecimalHelper = false;
  for (const rpn of [parsed.rpn, ...parsed.subExprs]) {
    for (let i = 0; i < rpn.length; i += 1) {
      const node = rpn[i];
      if (node?.k !== "ident" || node.bound) {
        continue;
      }
      const members: string[] = [];
      for (let j = i + 1; j < rpn.length; j += 1) {
        const next = rpn[j];
        if (next?.k !== "member") {
          break;
        }
        members.push(next.name);
      }
      const first = members[0];
      if (node.name === "steps" && first) {
        referencedSteps.add(first);
      } else if (node.name === "input" && first) {
        referencedInputs.add(members.join("."));
      } else if (
        node.name === "dec" &&
        first &&
        ["add", "sub", "mul", "div", "gte", "gt", "lte", "lt", "eq"].includes(first)
      ) {
        usesDecimalHelper = true;
      }
    }
  }

  return {
    ok: true,
    referencedSteps: [...referencedSteps],
    referencedInputs: [...referencedInputs],
    usesDecimalHelper,
  };
}

export function extractTemplateInterpolations(template: string): string[] {
  const exprs: string[] = [];
  const regex = /\$\{([^}]+)\}/g;
  let match: RegExpExecArray | null = regex.exec(template);
  while (match !== null) {
    const expr = match[1];
    if (expr !== undefined) {
      exprs.push(expr);
    }
    match = regex.exec(template);
  }
  return exprs;
}

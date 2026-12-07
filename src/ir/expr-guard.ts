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

function stripStringLiterals(expr: string): string {
  let out = "";
  let i = 0;
  while (i < expr.length) {
    const ch = expr[i];
    if (ch === "'" || ch === '"' || ch === "`") {
      const quote = ch;
      out += " ";
      i += 1;
      while (i < expr.length) {
        const inner = expr[i];
        if (inner === "\\") {
          i += 2;
          continue;
        }
        if (inner === quote) {
          i += 1;
          break;
        }
        i += 1;
      }
      continue;
    }
    out += ch;
    i += 1;
  }
  return out;
}

function findSingleEqualsAssignment(code: string): boolean {
  for (let i = 0; i < code.length; i += 1) {
    if (code[i] !== "=") {
      continue;
    }
    const prev = i > 0 ? code[i - 1] : "";
    const next = i + 1 < code.length ? code[i + 1] : "";
    // Allow ===, !==, ==, !=, >=, <=, =>
    if (prev === "=" || prev === "!" || prev === ">" || prev === "<") {
      continue;
    }
    if (next === "=" || next === ">") {
      continue;
    }
    return true;
  }
  return false;
}

export function validateExpr(expr: string): ExprValidationResult {
  const trimmed = expr.trim();
  if (trimmed.length === 0) {
    return {
      ok: false,
      reason: "Expression cannot be empty",
      referencedSteps: [],
      referencedInputs: [],
      usesDecimalHelper: false,
    };
  }

  const stripped = stripStringLiterals(trimmed);

  for (const seq of FORBIDDEN_PUNCTUATION_SEQUENCES) {
    if (stripped.includes(seq)) {
      return {
        ok: false,
        reason: `Forbidden token '${seq}' in expression`,
        token: seq,
        referencedSteps: [],
        referencedInputs: [],
        usesDecimalHelper: false,
      };
    }
  }

  if (findSingleEqualsAssignment(stripped)) {
    return {
      ok: false,
      reason: "Assignment operator '=' is forbidden in expression",
      token: "=",
      referencedSteps: [],
      referencedInputs: [],
      usesDecimalHelper: false,
    };
  }

  const identRegex = /\b[A-Za-z_$][A-Za-z0-9_$]*\b/g;
  let match: RegExpExecArray | null = identRegex.exec(stripped);
  while (match !== null) {
    const ident = match[0];
    // Ignore property access names right after '.' (e.g. steps.foo.new is still suspicious, wait: allow `.delete`? No, checking root identifiers or all occurrences except safe method names)
    const idx = match.index;
    const prevNonSpace = idx > 0 ? stripped[idx - 1] : "";
    if (prevNonSpace !== "." && FORBIDDEN_IDENTIFIERS.has(ident)) {
      return {
        ok: false,
        reason: `Forbidden identifier '${ident}' in expression`,
        token: ident,
        referencedSteps: [],
        referencedInputs: [],
        usesDecimalHelper: false,
      };
    }
    match = identRegex.exec(stripped);
  }

  const referencedSteps = new Set<string>();
  const stepRefRegex = /\bsteps\.([a-zA-Z_][a-zA-Z0-9_]*)\b/g;
  let stepMatch: RegExpExecArray | null = stepRefRegex.exec(stripped);
  while (stepMatch !== null) {
    const stepId = stepMatch[1];
    if (stepId) {
      referencedSteps.add(stepId);
    }
    stepMatch = stepRefRegex.exec(stripped);
  }

  const referencedInputs = new Set<string>();
  const inputRefRegex = /\binput\.([a-zA-Z_][a-zA-Z0-9_.]*)\b/g;
  let inputMatch: RegExpExecArray | null = inputRefRegex.exec(stripped);
  while (inputMatch !== null) {
    const inputPath = inputMatch[1];
    if (inputPath) {
      referencedInputs.add(inputPath);
    }
    inputMatch = inputRefRegex.exec(stripped);
  }

  const usesDecimalHelper = /\bdec\.(add|sub|mul|div|gte|gt|lte|lt|eq)\b/.test(stripped);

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

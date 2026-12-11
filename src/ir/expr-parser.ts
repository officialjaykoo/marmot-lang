// MMX-IR expression grammar (docs/spec/01-mmx-ir-schema-and-samples.md 2.2, 06 S1.0).
// Tokenizer = a character state machine; parser = shunting-yard with an operator stack, producing
// postfix (RPN) nodes. Nothing here recurses: template interpolations are parsed from a work list.

export type ExprTokenKind = "num" | "str" | "template" | "ident" | "punct" | "invalid";

export interface ExprToken {
  kind: ExprTokenKind;
  /** Source text of the token (for `str` and `template`, including the quotes). */
  text: string;
  /** 0-based offset in the expression it belongs to. */
  pos: number;
  /** `template` only: the source of each `${...}` interpolation, in order. */
  interpolations?: string[];
}

export type RpnNode =
  | { k: "num"; text: string; float: boolean }
  | { k: "str"; text: string }
  | { k: "template"; text: string; parts: number[] }
  | { k: "ident"; name: string; bound: boolean }
  | { k: "member"; name: string; optional: boolean }
  | { k: "index" }
  | { k: "call"; argc: number }
  | { k: "array"; count: number }
  | { k: "unary"; op: "!" | "-" }
  | { k: "binary"; op: string }
  | { k: "cond" }
  | { k: "lambda"; params: string[] }
  | { k: "group" };

export interface ParsedExpr {
  /** Postfix nodes of the main expression. */
  rpn: RpnNode[];
  /** Postfix nodes of every template interpolation; `template` nodes refer to them by index. */
  subExprs: RpnNode[][];
  /** All tokens, including those of template interpolations (for forbidden-token checks). */
  tokens: ExprToken[];
}

export interface ExprSyntaxError {
  message: string;
  token: string;
}

const PUNCTUATORS = [
  "===",
  "!==",
  "??=",
  "&&=",
  "||=",
  "...",
  "**",
  "=>",
  "==",
  "!=",
  ">=",
  "<=",
  "&&",
  "||",
  "??",
  "?.",
  "+=",
  "-=",
  "*=",
  "/=",
  "%=",
  "++",
  "--",
  "+",
  "-",
  "*",
  "/",
  "%",
  "<",
  ">",
  "!",
  "=",
  "?",
  ":",
  ".",
  ",",
  "(",
  ")",
  "[",
  "]",
  "{",
  "}",
  ";",
  "&",
  "|",
  "^",
  "~",
];

/** Binary operators of the grammar and their precedence (higher binds tighter). */
export const BINARY_PRECEDENCE: ReadonlyMap<string, number> = new Map([
  ["??", 3],
  ["||", 4],
  ["&&", 5],
  ["===", 9],
  ["!==", 9],
  ["==", 9],
  ["!=", 9],
  ["<", 10],
  [">", 10],
  ["<=", 10],
  [">=", 10],
  ["+", 12],
  ["-", 12],
  ["*", 13],
  ["/", 13],
  ["%", 13],
]);
const UNARY_PRECEDENCE = 15;
const TERNARY_PRECEDENCE = 1;
const LAMBDA_PRECEDENCE = 0;

function isIdentStart(ch: string): boolean {
  return /^[A-Za-z_$]$/.test(ch);
}

function isIdentPart(ch: string): boolean {
  return /^[A-Za-z0-9_$]$/.test(ch);
}

function isDigit(ch: string): boolean {
  return ch >= "0" && ch <= "9";
}

/** Splits one expression into tokens. Stops at the first lexical error. */
export function tokenizeExpr(src: string): { tokens: ExprToken[]; error?: ExprSyntaxError } {
  const tokens: ExprToken[] = [];
  let i = 0;
  while (i < src.length) {
    const ch = src.charAt(i);
    if (ch === " " || ch === "\t" || ch === "\n" || ch === "\r") {
      i += 1;
      continue;
    }
    const start = i;
    if (isDigit(ch)) {
      while (i < src.length && isDigit(src.charAt(i))) {
        i += 1;
      }
      if (src.charAt(i) === "." && isDigit(src.charAt(i + 1))) {
        i += 1;
        while (i < src.length && isDigit(src.charAt(i))) {
          i += 1;
        }
      }
      tokens.push({ kind: "num", text: src.slice(start, i), pos: start });
      continue;
    }
    if (isIdentStart(ch)) {
      while (i < src.length && isIdentPart(src.charAt(i))) {
        i += 1;
      }
      tokens.push({ kind: "ident", text: src.slice(start, i), pos: start });
      continue;
    }
    if (ch === "'" || ch === '"') {
      i += 1;
      let closed = false;
      while (i < src.length) {
        const inner = src.charAt(i);
        if (inner === "\\") {
          i += 2;
          continue;
        }
        i += 1;
        if (inner === ch) {
          closed = true;
          break;
        }
      }
      if (!closed) {
        return { tokens, error: syntaxError(start, "unterminated string literal", ch) };
      }
      tokens.push({ kind: "str", text: src.slice(start, i), pos: start });
      continue;
    }
    if (ch === "`") {
      i += 1;
      const interpolations: string[] = [];
      let closed = false;
      while (i < src.length) {
        const inner = src.charAt(i);
        if (inner === "\\") {
          i += 2;
          continue;
        }
        if (inner === "`") {
          i += 1;
          closed = true;
          break;
        }
        if (inner === "$" && src.charAt(i + 1) === "{") {
          const exprStart = i + 2;
          let j = exprStart;
          let quote = "";
          while (j < src.length) {
            const c = src.charAt(j);
            if (quote !== "") {
              if (c === "\\") {
                j += 2;
                continue;
              }
              if (c === quote) {
                quote = "";
              }
            } else if (c === "'" || c === '"') {
              quote = c;
            } else if (c === "`") {
              return {
                tokens,
                error: syntaxError(j, "nested template literals are not allowed", "`"),
              };
            } else if (c === "}") {
              break;
            }
            j += 1;
          }
          if (j >= src.length) {
            return { tokens, error: syntaxError(i, "unterminated '${' in template literal", "${") };
          }
          interpolations.push(src.slice(exprStart, j));
          i = j + 1;
          continue;
        }
        i += 1;
      }
      if (!closed) {
        return { tokens, error: syntaxError(start, "unterminated template literal", "`") };
      }
      tokens.push({ kind: "template", text: src.slice(start, i), pos: start, interpolations });
      continue;
    }
    const punct = PUNCTUATORS.find((p) => src.startsWith(p, i));
    if (punct !== undefined) {
      // `?.` followed by a digit is `?` then a number (as in JavaScript).
      if (punct === "?." && isDigit(src.charAt(i + 2))) {
        tokens.push({ kind: "punct", text: "?", pos: start });
        i += 1;
        continue;
      }
      tokens.push({ kind: "punct", text: punct, pos: start });
      i += punct.length;
      continue;
    }
    tokens.push({ kind: "invalid", text: ch, pos: start });
    i += 1;
  }
  return { tokens };
}

function syntaxError(pos: number, detail: string, token: string): ExprSyntaxError {
  return {
    message: `Syntax error in expression at position ${pos + 1}: ${detail}`,
    token,
  };
}

type StackItem =
  | { t: "op"; op: string; prec: number; unary: boolean }
  | { t: "lambda"; params: string[] }
  | { t: "group"; pos: number }
  | { t: "call"; argc: number; pos: number }
  | { t: "array"; count: number; pos: number }
  | { t: "index"; pos: number }
  | { t: "question"; pos: number }
  | { t: "colon" };

function emitStackItem(item: StackItem, out: RpnNode[]): void {
  if (item.t === "op") {
    if (item.unary) {
      out.push({ k: "unary", op: item.op === "!" ? "!" : "-" });
    } else {
      out.push({ k: "binary", op: item.op });
    }
  } else if (item.t === "lambda") {
    out.push({ k: "lambda", params: item.params });
  } else if (item.t === "colon") {
    out.push({ k: "cond" });
  }
}

function precedenceOf(item: StackItem): number {
  if (item.t === "op") {
    return item.prec;
  }
  if (item.t === "colon") {
    return TERNARY_PRECEDENCE;
  }
  return -1;
}

function describe(token: ExprToken): string {
  return token.kind === "str" || token.kind === "template" ? "string" : `'${token.text}'`;
}

/** Lambda parameters starting at token `i` (`x =>`, `() =>`, `(a, b) =>`), or null. */
function lambdaParamsAt(tokens: ExprToken[], i: number): { params: string[]; next: number } | null {
  const first = tokens[i];
  if (first?.kind === "ident" && tokens[i + 1]?.text === "=>") {
    return { params: [first.text], next: i + 2 };
  }
  if (first?.text !== "(") {
    return null;
  }
  const params: string[] = [];
  let j = i + 1;
  if (tokens[j]?.text === ")") {
    return tokens[j + 1]?.text === "=>" ? { params, next: j + 2 } : null;
  }
  while (j < tokens.length) {
    const tok = tokens[j];
    if (tok?.kind !== "ident") {
      return null;
    }
    params.push(tok.text);
    const sep = tokens[j + 1];
    if (sep?.text === ",") {
      j += 2;
      continue;
    }
    if (sep?.text === ")" && tokens[j + 2]?.text === "=>") {
      return { params, next: j + 3 };
    }
    return null;
  }
  return null;
}

/** Parses one token list to postfix (shunting-yard). Idents inside an arrow body are marked bound. */
function parseTokens(
  tokens: ExprToken[],
  endPos: number,
): { rpn: RpnNode[]; error?: ExprSyntaxError } {
  const out: RpnNode[] = [];
  const stack: StackItem[] = [];
  let expectOperand = true;
  let lastToken: ExprToken | undefined;

  const boundNames = (): Set<string> => {
    const names = new Set<string>();
    for (const item of stack) {
      if (item.t === "lambda") {
        for (const p of item.params) {
          names.add(p);
        }
      }
    }
    return names;
  };

  // Pops operators down to the nearest marker (group / call / array / index / question).
  const popOperators = (): void => {
    let top = stack[stack.length - 1];
    while (top && (top.t === "op" || top.t === "lambda" || top.t === "colon")) {
      emitStackItem(top, out);
      stack.pop();
      top = stack[stack.length - 1];
    }
  };

  let i = 0;
  while (i < tokens.length) {
    const tok = tokens[i];
    if (!tok) {
      break;
    }
    const text = tok.text;

    if (expectOperand) {
      const lambda = lambdaParamsAt(tokens, i);
      if (lambda) {
        stack.push({ t: "lambda", params: lambda.params });
        lastToken = tokens[lambda.next - 1];
        i = lambda.next;
        continue;
      }
      if (tok.kind === "num") {
        out.push({ k: "num", text, float: text.includes(".") });
        expectOperand = false;
      } else if (tok.kind === "str") {
        out.push({ k: "str", text });
        expectOperand = false;
      } else if (tok.kind === "template") {
        out.push({ k: "template", text, parts: [] });
        expectOperand = false;
      } else if (tok.kind === "ident") {
        out.push({ k: "ident", name: text, bound: boundNames().has(text) });
        expectOperand = false;
      } else if (text === "!" || text === "-") {
        stack.push({ t: "op", op: text, prec: UNARY_PRECEDENCE, unary: true });
      } else if (text === "(") {
        stack.push({ t: "group", pos: tok.pos });
      } else if (text === "[") {
        stack.push({ t: "array", count: 0, pos: tok.pos });
      } else if (text === ")" && stack[stack.length - 1]?.t === "call") {
        const call = stack.pop();
        if (call?.t === "call" && call.argc > 0) {
          return { rpn: out, error: syntaxError(tok.pos, "trailing ',' in call arguments", ",") };
        }
        out.push({ k: "call", argc: 0 });
        expectOperand = false;
      } else if (text === "]" && stack[stack.length - 1]?.t === "array") {
        const arr = stack.pop();
        if (arr?.t === "array" && arr.count > 0) {
          return { rpn: out, error: syntaxError(tok.pos, "trailing ',' in array literal", ",") };
        }
        out.push({ k: "array", count: 0 });
        expectOperand = false;
      } else {
        const after = lastToken ? ` after '${lastToken.text}'` : "";
        return {
          rpn: out,
          error: syntaxError(tok.pos, `expected an operand${after}, found ${describe(tok)}`, text),
        };
      }
      lastToken = tok;
      i += 1;
      continue;
    }

    // Operator position.
    const prec = BINARY_PRECEDENCE.get(text);
    if (tok.kind === "punct" && prec !== undefined) {
      let top = stack[stack.length - 1];
      while (top && precedenceOf(top) >= prec) {
        emitStackItem(top, out);
        stack.pop();
        top = stack[stack.length - 1];
      }
      stack.push({ t: "op", op: text, prec, unary: false });
      expectOperand = true;
    } else if (text === "." || text === "?.") {
      const name = tokens[i + 1];
      if (name?.kind !== "ident") {
        return {
          rpn: out,
          error: syntaxError(tok.pos, `expected a property name after '${text}'`, text),
        };
      }
      out.push({ k: "member", name: name.text, optional: text === "?." });
      lastToken = name;
      i += 2;
      continue;
    } else if (text === "(") {
      stack.push({ t: "call", argc: 0, pos: tok.pos });
      expectOperand = true;
    } else if (text === "[") {
      stack.push({ t: "index", pos: tok.pos });
      expectOperand = true;
    } else if (text === ",") {
      popOperators();
      const top = stack[stack.length - 1];
      if (top?.t === "call") {
        top.argc += 1;
      } else if (top?.t === "array") {
        top.count += 1;
      } else {
        return { rpn: out, error: syntaxError(tok.pos, "unexpected ','", ",") };
      }
      expectOperand = true;
    } else if (text === ")") {
      popOperators();
      const top = stack.pop();
      if (top?.t === "group") {
        out.push({ k: "group" });
      } else if (top?.t === "call") {
        out.push({ k: "call", argc: top.argc + 1 });
      } else {
        const detail = top?.t === "question" ? "'?' without ':'" : "unmatched ')'";
        return { rpn: out, error: syntaxError(tok.pos, detail, ")") };
      }
    } else if (text === "]") {
      popOperators();
      const top = stack.pop();
      if (top?.t === "array") {
        out.push({ k: "array", count: top.count + 1 });
      } else if (top?.t === "index") {
        out.push({ k: "index" });
      } else {
        const detail = top?.t === "question" ? "'?' without ':'" : "unmatched ']'";
        return { rpn: out, error: syntaxError(tok.pos, detail, "]") };
      }
    } else if (text === "?") {
      let top = stack[stack.length - 1];
      while (top && precedenceOf(top) > TERNARY_PRECEDENCE) {
        emitStackItem(top, out);
        stack.pop();
        top = stack[stack.length - 1];
      }
      stack.push({ t: "question", pos: tok.pos });
      expectOperand = true;
    } else if (text === ":") {
      popOperators();
      const top = stack[stack.length - 1];
      if (top?.t !== "question") {
        return { rpn: out, error: syntaxError(tok.pos, "':' without '?'", ":") };
      }
      stack.pop();
      stack.push({ t: "colon" });
      expectOperand = true;
    } else {
      const detail =
        tok.kind === "punct" || tok.kind === "invalid"
          ? `'${text}' is not allowed here`
          : `missing operator before ${describe(tok)}`;
      return { rpn: out, error: syntaxError(tok.pos, detail, text) };
    }
    lastToken = tok;
    i += 1;
  }

  if (expectOperand) {
    const detail = lastToken
      ? `expression ends after '${lastToken.text}'`
      : "expression cannot be empty";
    return { rpn: out, error: syntaxError(endPos, detail, lastToken?.text ?? "") };
  }
  popOperators();
  const unclosed = stack.pop();
  if (unclosed) {
    const detail =
      unclosed.t === "question"
        ? "'?' without ':'"
        : unclosed.t === "array" || unclosed.t === "index"
          ? "unclosed '['"
          : "unclosed '('";
    const pos = "pos" in unclosed ? unclosed.pos : endPos;
    return { rpn: out, error: syntaxError(pos, detail, detail.includes("[") ? "[" : "(") };
  }
  return { rpn: out };
}

/**
 * Structural rules that postfix order makes easy to check with a stack of flags:
 * an arrow function may only be a call argument, and `??` is not mixed with `&&`/`||`
 * without parentheses (as in JavaScript).
 */
function checkStructure(rpn: RpnNode[], endPos: number): ExprSyntaxError | undefined {
  const stack: { lambda: boolean; logical: string }[] = [];
  const take = (n: number): { lambda: boolean; logical: string }[] =>
    stack.splice(stack.length - n, n);
  for (const node of rpn) {
    if (node.k === "call") {
      const items = take(node.argc + 1);
      if (items[0]?.lambda) {
        return syntaxError(endPos, "an arrow function can only be a call argument", "=>");
      }
      stack.push({ lambda: false, logical: "" });
      continue;
    }
    if (node.k === "group") {
      const item = stack.pop();
      if (item?.lambda) {
        return syntaxError(endPos, "an arrow function can only be a call argument", "=>");
      }
      stack.push({ lambda: false, logical: "" });
      continue;
    }
    let arity = 0;
    if (node.k === "member" || node.k === "unary" || node.k === "lambda") {
      arity = 1;
    } else if (node.k === "index" || node.k === "binary") {
      arity = 2;
    } else if (node.k === "cond") {
      arity = 3;
    } else if (node.k === "array") {
      arity = node.count;
    }
    const items = take(arity);
    if (items.some((item) => item.lambda)) {
      return syntaxError(endPos, "an arrow function can only be a call argument", "=>");
    }
    if (node.k === "binary" && (node.op === "??" || node.op === "&&" || node.op === "||")) {
      const mixes = items.some(
        (item) =>
          item.logical !== "" &&
          item.logical !== node.op &&
          (node.op === "??") !== (item.logical === "??"),
      );
      if (mixes) {
        return syntaxError(
          endPos,
          "'??' cannot be mixed with '&&' or '||' without parentheses",
          "??",
        );
      }
    }
    stack.push({
      lambda: node.k === "lambda",
      logical: node.k === "binary" && ["??", "&&", "||"].includes(node.op) ? node.op : "",
    });
  }
  if (stack[stack.length - 1]?.lambda) {
    return syntaxError(endPos, "an arrow function can only be a call argument", "=>");
  }
  return undefined;
}

/** Tokenizes an expression and every template interpolation in it (work list, no recursion). */
export function tokenizeAll(src: string): { tokens: ExprToken[]; error?: ExprSyntaxError } {
  const all: ExprToken[] = [];
  const work: string[] = [src];
  for (let w = 0; w < work.length; w += 1) {
    const result = tokenizeExpr(work[w] ?? "");
    all.push(...result.tokens);
    if (result.error) {
      return { tokens: all, error: result.error };
    }
    for (const tok of result.tokens) {
      if (tok.kind === "template") {
        work.push(...(tok.interpolations ?? []));
      }
    }
  }
  return { tokens: all };
}

/** Parses an expression (and its template interpolations) to postfix form. */
export function parseExpr(src: string): { parsed?: ParsedExpr; error?: ExprSyntaxError } {
  const subExprs: RpnNode[][] = [];
  const allTokens: ExprToken[] = [];
  const work: { src: string; target: number }[] = [{ src, target: -1 }];
  let main: RpnNode[] = [];
  for (let w = 0; w < work.length; w += 1) {
    const item = work[w];
    if (!item) {
      break;
    }
    const lexed = tokenizeExpr(item.src);
    allTokens.push(...lexed.tokens);
    if (lexed.error) {
      return { error: lexed.error };
    }
    const result = parseTokens(lexed.tokens, item.src.trimEnd().length);
    if (result.error) {
      return { error: result.error };
    }
    const structural = checkStructure(result.rpn, item.src.trimEnd().length);
    if (structural) {
      return { error: structural };
    }
    // Link template nodes to their interpolations, in token order.
    const templates = lexed.tokens.filter((t) => t.kind === "template");
    let templateIndex = 0;
    for (const node of result.rpn) {
      if (node.k === "template") {
        const tok = templates[templateIndex];
        templateIndex += 1;
        for (const part of tok?.interpolations ?? []) {
          node.parts.push(subExprs.length);
          work.push({ src: part, target: subExprs.length });
          subExprs.push([]);
        }
      }
    }
    if (item.target < 0) {
      main = result.rpn;
    } else {
      subExprs[item.target] = result.rpn;
    }
  }
  return { parsed: { rpn: main, subExprs, tokens: allTokens } };
}

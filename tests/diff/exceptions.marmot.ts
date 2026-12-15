// Exceptions: throw, try/catch/finally, error classes, instanceof.

class NotFound extends Error {
  key: string;
  constructor(key: string) {
    super(`missing ${key}`);
    this.name = "NotFound";
    this.key = key;
  }
}

class Deep extends NotFound {}

function find(m: Map<string, number>, k: string): number {
  const v = m.get(k);
  if (v === undefined) {
    throw new NotFound(k);
  }
  return v;
}

function safe(m: Map<string, number>, k: string): string {
  try {
    return `${find(m, k)}`;
  } catch (e) {
    if (e instanceof NotFound) {
      return `nf ${e.key} ${e.message} ${e.name}`;
    }
    return `other ${e.message}`;
  }
}

function sum(xs: number[]): number {
  let t = 0;
  for (const x of xs) {
    if (x < 0) {
      throw new Error("negative");
    }
    t += x;
  }
  return t;
}

function cleanup(xs: number[]): string[] {
  const log: string[] = [];
  try {
    log.push("start");
    const s = sum(xs);
    log.push(`sum ${s}`);
  } catch (e) {
    log.push(`caught ${e.name}: ${e.message}`);
  } finally {
    log.push("finally");
  }
  return log;
}

class Bad extends Error {
  code: number;
  constructor(message: string, code: number) {
    super(message);
    this.name = "Bad";
    this.code = code;
  }
}

function check(n: number): number {
  if (n > 2) {
    throw new Bad(`too big ${n}`, n);
  }
  return n * 10;
}

function label(n: number): string {
  return `n${n}`;
}

function build(xs: number[]): string[] {
  const out: string[] = [];
  for (const x of xs) {
    out.push(`${label(x)}:${check(x)}:${label(x + 1)}`);
  }
  return out;
}

function pick(flag: boolean, n: number): number {
  return flag ? check(n) + check(n - 1) : 0;
}

function both(a: number, b: number): boolean {
  return check(a) > 0 && check(b) > 0;
}

function loop(xs: number[]): string {
  const seen: string[] = [];
  for (const x of xs) {
    try {
      seen.push(`${check(x)}`);
    } catch (e) {
      if (e instanceof Bad) {
        seen.push(`bad${e.code}`);
        if (e.code > 4) {
          break;
        }
        continue;
      }
      throw e;
    }
  }
  return seen.join(",");
}

function rethrow(n: number): string {
  try {
    try {
      return `${check(n)}`;
    } catch (e) {
      throw new Error(`wrapped ${e.message}`);
    }
  } catch (e2) {
    return e2.message;
  }
}

function withFinally(n: number): string[] {
  const log: string[] = [];
  try {
    try {
      log.push("a");
      check(n);
      log.push("b");
    } finally {
      log.push("fin");
    }
  } catch (e) {
    log.push(`outer ${e.name}`);
  }
  return log;
}

function viaClosure(fs: ((x: number) => number)[], x: number): string {
  const parts: string[] = [];
  for (const f of fs) {
    try {
      parts.push(`${f(x)}`);
    } catch (e) {
      parts.push(`E(${e.message})`);
    }
  }
  return parts.join(" ");
}

function counted(limit: number): number {
  let i = 0;
  while (check(i) < limit) {
    i += 1;
  }
  return i;
}

export function main(cli: Cli): Exit {
  const m = new Map<string, number>();
  m.set("a", 1);
  const lines: string[] = [];
  lines.push(safe(m, "a"));
  lines.push(safe(m, "b"));
  lines.push(cleanup([1, 2]).join(","));
  lines.push(cleanup([1, -2]).join(","));
  const d = new Deep("z");
  lines.push(`${d.name} ${d.message} ${d instanceof NotFound} ${d instanceof Deep}`);
  const e0 = new Error();
  lines.push(`[${e0.message}] ${e0.name}`);
  try {
    throw new Deep("q");
  } catch (x) {
    lines.push(`${x instanceof Deep} ${x instanceof NotFound} ${x instanceof Error}`);
  }
  
  try {
    lines.push(build([1, 2, 3]).join("|"));
  } catch (e) {
    lines.push(`build failed: ${e.message}`);
  }
  lines.push(build([0, 1]).join("|"));
  try {
    lines.push(`${pick(true, 2)} ${pick(false, 9)}`);
    lines.push(`${pick(true, 3)}`);
  } catch (e) {
    lines.push(`pick ${e.message}`);
  }
  try {
    lines.push(`${both(1, 2)}`);
    lines.push(`${both(1, 7)}`);
  } catch (e) {
    lines.push(`both ${e.message}`);
  }
  lines.push(loop([1, 3, 2, 5, 1]));
  lines.push(rethrow(1));
  lines.push(rethrow(4));
  lines.push(withFinally(1).join(","));
  lines.push(withFinally(9).join(","));
  const k = 2;
  lines.push(viaClosure([(x: number): number => x + k, (x: number): number => check(x * k)], 2));
  try {
    lines.push(`${counted(25)}`);
  } catch (e) {
    lines.push(`counted ${e.message}`);
  }
  if (cli.args.length > 0) {
    throw new Bad("uncaught one", 1);
  }
  return { code: 0, stdout: lines.join("\n") + "\n", stderr: "" };
}

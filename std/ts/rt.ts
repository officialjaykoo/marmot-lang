import { Database } from "bun:sqlite";
import { randomUUID } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
// MarmotLang TS backend runtime (copied next to generated code as mmx_rt.ts).
// The meaning of every std function and capability here is the reference for later backends.
import { spawnSync } from "bun";

// ---------- core types ----------

export type Option<T> = { readonly kind: "some"; readonly value: T } | { readonly kind: "none" };
export type Result<T, E> =
  | { readonly kind: "ok"; readonly value: T }
  | { readonly kind: "err"; readonly error: E };
export type Json =
  | { readonly kind: "null" }
  | { readonly kind: "bool"; readonly value: boolean }
  | { readonly kind: "number"; readonly value: number }
  | { readonly kind: "string"; readonly value: string }
  | { readonly kind: "array"; readonly items: readonly Json[] }
  | { readonly kind: "object"; readonly fields: ReadonlyMap<string, Json> };
export type FsError = "NOT_FOUND" | "NOT_A_DIR" | "OUTSIDE_ROOT" | "IO_ERROR";
export type NetError = "INVALID_URL" | "NETWORK_ERROR" | "TIMEOUT";
export type NetResponse = { readonly status: number; readonly body: string };
export type DbError = "DUPLICATE_ID" | "NOT_FOUND";
export type Cli = { readonly args: readonly string[]; readonly flags: ReadonlyMap<string, string> };
export type Exit = { readonly code: number; readonly stdout: string; readonly stderr: string };
export type HttpRequest = {
  readonly method: string;
  readonly path: string;
  readonly query: ReadonlyMap<string, string>;
  readonly body: string;
};
export type Check = { readonly ok: boolean; readonly message: string; readonly at: string };
export type Tests = readonly (readonly [string, () => readonly Check[]])[];
export type HttpResponse = { readonly status: number; readonly body: Json };

/** Stops the program: a guarantee the language does not make (overflow, division by zero). */
export class MmxPanic extends Error {
  constructor(message: string) {
    super(`mmx: ${message}`);
    this.name = "MmxPanic";
  }
}

export function panic(message: string): never {
  throw new MmxPanic(message);
}

// ---------- globals ----------

export function some<T>(value: T): Option<T> {
  return { kind: "some", value };
}
export function none<T>(): Option<T> {
  return { kind: "none" };
}
export function ok<T, E>(value: T): Result<T, E> {
  return { kind: "ok", value };
}
export function err<T, E>(error: E): Result<T, E> {
  return { kind: "err", error };
}
export function unwrapOr<T>(o: Option<T>, fallback: T): T {
  return o.kind === "some" ? o.value : fallback;
}
export function range(start: number, end: number): readonly number[] {
  const out: number[] = [];
  for (let i = start; i < end; i++) {
    out.push(i);
  }
  return out;
}
export function toInt(s: string): Option<number> {
  if (!/^-?\d+$/.test(s)) {
    return none();
  }
  const n = Number(s);
  return Number.isSafeInteger(n) ? some(n) : none();
}
export function toFloat(n: number): number {
  return n;
}
export function floatToInt(x: number): Option<number> {
  return Number.isSafeInteger(x) ? some(x === 0 ? 0 : x) : none();
}
export function ichk(n: number): number {
  if (!Number.isSafeInteger(n)) {
    panic("int overflow (beyond ±(2^53-1))");
  }
  return n === 0 ? 0 : n;
}
export function intDiv(a: number, b: number): number {
  if (b === 0) {
    panic("division by zero in intDiv");
  }
  // Exact for safe integers (a / b rounded first could land on the next integer).
  return ichk((a - (a % b)) / b);
}
export function imod(a: number, b: number): number {
  if (b === 0) {
    panic("remainder by zero (%)");
  }
  const r = a % b;
  return r === 0 ? 0 : r;
}
export function at<T>(xs: readonly T[], i: number): Option<T> {
  return i >= 0 && i < xs.length ? some(xs[i] as T) : none();
}
export function mapGet<K, V>(m: ReadonlyMap<K, V>, k: K): Option<V> {
  return m.has(k) ? some(m.get(k) as V) : none();
}
export function includes(xs: readonly unknown[], x: unknown): boolean {
  return xs.includes(x);
}

export function equals(a: unknown, b: unknown): boolean {
  if (a === b) {
    return true;
  }
  if (a instanceof Decimal && b instanceof Decimal) {
    return dec.cmp(a, b) === 0;
  }
  if (Array.isArray(a) && Array.isArray(b)) {
    return a.length === b.length && a.every((x, i) => equals(x, b[i]));
  }
  if (a instanceof Map && b instanceof Map) {
    if (a.size !== b.size) {
      return false;
    }
    for (const [k, v] of a) {
      if (!b.has(k) || !equals(v, b.get(k))) {
        return false;
      }
    }
    return true;
  }
  if (isPlainObject(a) && isPlainObject(b)) {
    const ka = Object.keys(a);
    const kb = Object.keys(b);
    return ka.length === kb.length && ka.every((k) => Object.hasOwn(b, k) && equals(a[k], b[k]));
  }
  return false;
}

function isPlainObject(v: unknown): v is Record<string, unknown> {
  return (
    typeof v === "object" &&
    v !== null &&
    !Array.isArray(v) &&
    !(v instanceof Map) &&
    !(v instanceof Decimal)
  );
}

// ---------- str ----------

function compareCodePoints(a: string, b: string): number {
  const x = Array.from(a);
  const y = Array.from(b);
  const n = Math.min(x.length, y.length);
  for (let i = 0; i < n; i++) {
    const d = (x[i]?.codePointAt(0) ?? 0) - (y[i]?.codePointAt(0) ?? 0);
    if (d !== 0) {
      return d < 0 ? -1 : 1;
    }
  }
  return x.length === y.length ? 0 : x.length < y.length ? -1 : 1;
}

export const str = {
  len(s: string): number {
    return Array.from(s).length;
  },
  chars(s: string): readonly string[] {
    return Array.from(s);
  },
  compare: compareCodePoints,
  stripPrefix(s: string, p: string): Option<string> {
    return s.startsWith(p) ? some(s.slice(p.length)) : none();
  },
  stripSuffix(s: string, p: string): Option<string> {
    return s.endsWith(p) ? some(s.slice(0, s.length - p.length)) : none();
  },
  /** Code points [start, end), clamped to the string; never splits a surrogate pair. */
  slice(s: string, start: number, end: number): string {
    const cs = Array.from(s);
    const a = Math.min(Math.max(start, 0), cs.length);
    const b = Math.min(Math.max(end, a), cs.length);
    return cs.slice(a, b).join("");
  },
  toFloat(s: string): Option<number> {
    if (!/^-?\d+(\.\d+)?([eE][+-]?\d+)?$/.test(s)) {
      return none();
    }
    const x = Number(s);
    return Number.isFinite(x) ? some(x === 0 ? 0 : x) : none();
  },
  fromInt(n: number): string {
    return String(n);
  },
  fromFloat(x: number): string {
    return String(x);
  },
};

// ---------- list (immutable arrays) ----------

export const list = {
  map<T, U>(xs: readonly T[], f: (x: T) => U): readonly U[] {
    return xs.map((x) => f(x));
  },
  filter<T>(xs: readonly T[], f: (x: T) => boolean): readonly T[] {
    return xs.filter((x) => f(x));
  },
  fold<T, A>(xs: readonly T[], init: A, f: (acc: A, x: T) => A): A {
    let acc = init;
    for (const x of xs) {
      acc = f(acc, x);
    }
    return acc;
  },
  get<T>(xs: readonly T[], i: number): Option<T> {
    return at(xs, i);
  },
  /** A new array with element i replaced; none when i is out of range. */
  set<T>(xs: readonly T[], i: number, x: T): Option<readonly T[]> {
    if (i < 0 || i >= xs.length) {
      return none();
    }
    const out = [...xs];
    out[i] = x;
    return some(out);
  },
};

// ---------- decimal ----------

/** Exact decimal: value = units / 10^scale. Never converted to floating point. */
export class Decimal {
  readonly units: bigint;
  readonly scale: number;
  constructor(units: bigint, scale: number) {
    this.units = units;
    this.scale = scale;
  }
  toString(): string {
    const neg = this.units < 0n;
    const digits = (neg ? -this.units : this.units).toString().padStart(this.scale + 1, "0");
    const intPart = digits.slice(0, digits.length - this.scale);
    const frac = digits.slice(digits.length - this.scale);
    return `${neg ? "-" : ""}${intPart}${this.scale > 0 ? `.${frac}` : ""}`;
  }
}

function pow10(n: number): bigint {
  return 10n ** BigInt(n);
}

function align(a: Decimal, b: Decimal): [bigint, bigint, number] {
  const s = Math.max(a.scale, b.scale);
  return [a.units * pow10(s - a.scale), b.units * pow10(s - b.scale), s];
}

function parseDecimal(s: string): Option<Decimal> {
  const m = /^(-?)(\d+)(?:\.(\d+))?$/.exec(s);
  if (m === null) {
    return none();
  }
  const frac = m[3] ?? "";
  const units = BigInt(`${m[2] ?? "0"}${frac}`);
  return some(new Decimal(m[1] === "-" ? -units : units, frac.length));
}

export const dec = {
  parse: parseDecimal,
  lit(s: string): Decimal {
    const d = parseDecimal(s);
    return d.kind === "some" ? d.value : panic(`bad decimal literal ${s}`);
  },
  fromInt(n: number): Decimal {
    return new Decimal(BigInt(n), 0);
  },
  add(a: Decimal, b: Decimal): Decimal {
    const [x, y, s] = align(a, b);
    return new Decimal(x + y, s);
  },
  sub(a: Decimal, b: Decimal): Decimal {
    const [x, y, s] = align(a, b);
    return new Decimal(x - y, s);
  },
  mul(a: Decimal, b: Decimal): Decimal {
    return new Decimal(a.units * b.units, a.scale + b.scale);
  },
  cmp(a: Decimal, b: Decimal): number {
    const [x, y] = align(a, b);
    return x < y ? -1 : x > y ? 1 : 0;
  },
  toString(d: Decimal): string {
    return d.toString();
  },
};

// ---------- map ----------

export const map = {
  empty<K, V>(): ReadonlyMap<K, V> {
    return new Map<K, V>();
  },
  set<K, V>(m: ReadonlyMap<K, V>, k: K, v: V): ReadonlyMap<K, V> {
    return new Map(m).set(k, v);
  },
  keys<K, V>(m: ReadonlyMap<K, V>): readonly K[] {
    return [...m.keys()];
  },
  values<K, V>(m: ReadonlyMap<K, V>): readonly V[] {
    return [...m.values()];
  },
  get: mapGet,
  map<K, V, U>(m: ReadonlyMap<K, V>, f: (k: K, v: V) => U): ReadonlyMap<K, U> {
    const out = new Map<K, U>();
    for (const [k, v] of m) {
      out.set(k, f(k, v));
    }
    return out;
  },
  filter<K, V>(m: ReadonlyMap<K, V>, f: (k: K, v: V) => boolean): ReadonlyMap<K, V> {
    const out = new Map<K, V>();
    for (const [k, v] of m) {
      if (f(k, v)) {
        out.set(k, v);
      }
    }
    return out;
  },
  fold<K, V, A>(m: ReadonlyMap<K, V>, init: A, f: (acc: A, k: K, v: V) => A): A {
    let acc = init;
    for (const [k, v] of m) {
      acc = f(acc, k, v);
    }
    return acc;
  },
};

// ---------- type descriptors (emitted by the compiler) ----------

export type Desc =
  | { readonly t: "int" | "float" | "bool" | "str" | "dec" | "json" | "opaque" }
  | { readonly t: "lit"; readonly v: string }
  | { readonly t: "arr"; readonly e: Desc }
  | { readonly t: "map"; readonly k: Desc; readonly v: Desc }
  | { readonly t: "rec"; readonly f: Readonly<Record<string, Desc>> }
  | { readonly t: "union"; readonly vs: readonly Desc[] }
  | { readonly t: "opt"; readonly e: Desc }
  | { readonly t: "res"; readonly ok: Desc; readonly err: Desc }
  | { readonly t: "ref"; readonly n: string; readonly a?: readonly Desc[] }
  | { readonly t: "gen"; readonly ps: readonly string[]; readonly b: Desc }
  | { readonly t: "tp"; readonly n: string }
  | { readonly t: "cap"; readonly c: string };
export type Types = Readonly<Record<string, Desc>>;

class BoundaryError extends Error {}

/** Replaces type parameters in a descriptor (not through named references, which stay lazy). */
function substDesc(d: Desc, env: ReadonlyMap<string, Desc>): Desc {
  switch (d.t) {
    case "tp":
      return env.get(d.n) ?? d;
    case "arr":
      return { t: "arr", e: substDesc(d.e, env) };
    case "opt":
      return { t: "opt", e: substDesc(d.e, env) };
    case "map":
      return { t: "map", k: substDesc(d.k, env), v: substDesc(d.v, env) };
    case "res":
      return { t: "res", ok: substDesc(d.ok, env), err: substDesc(d.err, env) };
    case "union":
      return { t: "union", vs: d.vs.map((x) => substDesc(x, env)) };
    case "rec": {
      const f: Record<string, Desc> = {};
      for (const [k, v] of Object.entries(d.f)) {
        f[k] = substDesc(v, env);
      }
      return { t: "rec", f };
    }
    case "ref":
      return d.a === undefined ? d : { t: "ref", n: d.n, a: d.a.map((x) => substDesc(x, env)) };
    default:
      return d;
  }
}

function deref(d: Desc, types: Types): Desc {
  let cur = d;
  for (let i = 0; i < 64 && cur.t === "ref"; i++) {
    const next = types[cur.n];
    if (next === undefined) {
      throw new BoundaryError(`unknown type ${cur.n}`);
    }
    if (next.t === "gen") {
      const args = cur.a ?? [];
      const env = new Map<string, Desc>();
      next.ps.forEach((p, k) => {
        env.set(p, args[k] ?? { t: "opaque" });
      });
      cur = substDesc(next.b, env);
    } else {
      cur = next;
    }
  }
  return cur;
}

function fits(v: unknown, d: Desc, types: Types): boolean {
  const r = deref(d, types);
  switch (r.t) {
    case "lit":
      return v === r.v;
    case "rec":
      return (
        isPlainObject(v) &&
        Object.entries(r.f).every(([k, fd]) => Object.hasOwn(v, k) && fits(v[k], fd, types))
      );
    case "union":
      return r.vs.some((x) => fits(v, x, types));
    case "int":
    case "float":
      return typeof v === "number";
    case "str":
      return typeof v === "string";
    case "bool":
      return typeof v === "boolean";
    case "dec":
      return v instanceof Decimal;
    default:
      return true;
  }
}

/** Marmot value → plain JS value (decimal becomes a string, Map an object, Json its JSON meaning). */
export function toJs(v: unknown, d: Desc, types: Types): unknown {
  const r = deref(d, types);
  switch (r.t) {
    case "int":
    case "float":
    case "bool":
    case "str":
    case "lit":
      return v;
    case "dec":
      return v instanceof Decimal ? v.toString() : panic("expected decimal");
    case "json":
      return jsonToJs(v as Json);
    case "arr":
      return (v as readonly unknown[]).map((x) => toJs(x, r.e, types));
    case "map": {
      const out: Record<string, unknown> = {};
      for (const [k, x] of v as ReadonlyMap<unknown, unknown>) {
        out[String(k)] = toJs(x, r.v, types);
      }
      return out;
    }
    case "rec": {
      const o = v as Record<string, unknown>;
      const out: Record<string, unknown> = {};
      for (const [k, fd] of Object.entries(r.f)) {
        out[k] = toJs(o[k], fd, types);
      }
      return out;
    }
    case "union": {
      const variant =
        r.vs.find((x) => fits(v, x, types)) ?? panic("value matches no union variant");
      return toJs(v, variant, types);
    }
    case "opt":
    case "res": {
      const o = v as Record<string, unknown>;
      if (r.t === "opt") {
        return o.kind === "some"
          ? { kind: "some", value: toJs(o.value, r.e, types) }
          : { kind: "none" };
      }
      return o.kind === "ok"
        ? { kind: "ok", value: toJs(o.value, r.ok, types) }
        : { error: toJs(o.error, r.err, types), kind: "err" }; // fields in name order, as records
    }
    default:
      return panic(`cannot convert ${r.t} to JSON`);
  }
}

/** Plain JS value → marmot value; throws on a shape that does not match. */
export function fromJs(x: unknown, d: Desc, types: Types): unknown {
  const r = deref(d, types);
  const bad = (): never => {
    throw new BoundaryError(`input does not match type ${JSON.stringify(r)}: ${JSON.stringify(x)}`);
  };
  switch (r.t) {
    case "int":
      return typeof x === "number" && Number.isSafeInteger(x) ? x : bad();
    case "float":
      return typeof x === "number" ? x : bad();
    case "bool":
      return typeof x === "boolean" ? x : bad();
    case "str":
      return typeof x === "string" ? x : bad();
    case "lit":
      return x === r.v ? x : bad();
    case "dec": {
      const p =
        typeof x === "string"
          ? parseDecimal(x)
          : typeof x === "number"
            ? parseDecimal(String(x))
            : none();
      return p.kind === "some" ? p.value : bad();
    }
    case "json":
      return jsFromJs(x);
    case "arr":
      return Array.isArray(x) ? x.map((i) => fromJs(i, r.e, types)) : bad();
    case "map": {
      if (!isPlainObject(x)) {
        return bad();
      }
      const out = new Map<unknown, unknown>();
      for (const [k, v] of Object.entries(x)) {
        out.set(fromJs(k, r.k, types), fromJs(v, r.v, types));
      }
      return out;
    }
    case "rec": {
      if (!isPlainObject(x)) {
        return bad();
      }
      const out: Record<string, unknown> = {};
      for (const [k, fd] of Object.entries(r.f)) {
        out[k] = fromJs(x[k] ?? null, fd, types);
      }
      return out;
    }
    case "union": {
      for (const variant of r.vs) {
        try {
          return fromJs(x, variant, types);
        } catch (e) {
          if (!(e instanceof BoundaryError)) {
            throw e;
          }
        }
      }
      return bad();
    }
    case "opt": {
      // `{ kind, value }` as `toJs` writes it (rows read back from Db), else null or the value.
      if (isPlainObject(x) && x.kind === "none" && Object.keys(x).length === 1) {
        return none();
      }
      if (isPlainObject(x) && x.kind === "some" && "value" in x && Object.keys(x).length === 2) {
        return some(fromJs(x.value, r.e, types));
      }
      return x === null || x === undefined ? none() : some(fromJs(x, r.e, types));
    }
    case "res": {
      if (isPlainObject(x) && x.kind === "ok" && "value" in x) {
        return ok(fromJs(x.value, r.ok, types));
      }
      if (isPlainObject(x) && x.kind === "err" && "error" in x) {
        return err(fromJs(x.error, r.err, types));
      }
      return bad();
    }
    default:
      return bad();
  }
}

// ---------- json ----------

function jsFromJs(x: unknown): Json {
  if (x === null || x === undefined) {
    return { kind: "null" };
  }
  if (typeof x === "boolean") {
    return { kind: "bool", value: x };
  }
  if (typeof x === "number") {
    return { kind: "number", value: x };
  }
  if (typeof x === "string") {
    return { kind: "string", value: x };
  }
  if (Array.isArray(x)) {
    return { kind: "array", items: x.map(jsFromJs) };
  }
  if (isPlainObject(x)) {
    const fields = new Map<string, Json>();
    for (const [k, v] of Object.entries(x)) {
      fields.set(k, jsFromJs(v));
    }
    return { kind: "object", fields };
  }
  return panic("not a JSON value");
}

export function jsonToJs(j: Json): unknown {
  switch (j.kind) {
    case "null":
      return null;
    case "bool":
    case "number":
    case "string":
      return j.value;
    case "array":
      return j.items.map(jsonToJs);
    case "object": {
      const out: Record<string, unknown> = {};
      for (const [k, v] of j.fields) {
        Object.defineProperty(out, k, {
          value: jsonToJs(v),
          enumerable: true,
          writable: true,
          configurable: true,
        });
      }
      return out;
    }
  }
}

export const json = {
  parse(text: string): Result<Json, string> {
    try {
      return ok(jsFromJs(JSON.parse(text)));
    } catch {
      return err("invalid JSON");
    }
  },
  stringify(v: Json): string {
    return JSON.stringify(jsonToJs(v));
  },
  encode(v: unknown, d: Desc, types: Types): Json {
    return jsFromJs(toJs(v, d, types));
  },
  get(v: Json, key: string): Option<Json> {
    return v.kind === "object" ? mapGet(v.fields, key) : none();
  },
};

// ---------- http ----------

export const http = {
  match(req: HttpRequest, method: string, pattern: string): Option<ReadonlyMap<string, string>> {
    if (req.method !== method) {
      return none();
    }
    const got = req.path.split("/");
    const want = pattern.split("/");
    if (got.length !== want.length) {
      return none();
    }
    const params = new Map<string, string>();
    for (let i = 0; i < want.length; i++) {
      const w = want[i] ?? "";
      const g = got[i] ?? "";
      if (w.startsWith(":")) {
        if (g === "") {
          return none();
        }
        try {
          params.set(w.slice(1), decodeURIComponent(g));
        } catch {
          return none();
        }
      } else if (w !== g) {
        return none();
      }
    }
    return some(params);
  },
};

// ---------- capabilities ----------

function outsideRoot(p: string): boolean {
  return (
    p.startsWith("/") ||
    p.startsWith("\\") ||
    /^[A-Za-z]:/.test(p) ||
    p.split(/[\\/]/).includes("..")
  );
}

export class Fs {
  readonly #root: string;
  constructor(root: string) {
    this.#root = root;
  }
  #full(p: string): Result<string, FsError> {
    return outsideRoot(p) ? err("OUTSIDE_ROOT") : ok(join(this.#root, p));
  }
  readText(path: string): Result<string, FsError> {
    const full = this.#full(path);
    if (full.kind === "err") {
      return full;
    }
    if (!existsSync(full.value) || statSync(full.value).isDirectory()) {
      return err("NOT_FOUND");
    }
    try {
      return ok(readFileSync(full.value, "utf8"));
    } catch {
      return err("IO_ERROR");
    }
  }
  writeText(path: string, text: string): Result<number, FsError> {
    const full = this.#full(path);
    if (full.kind === "err") {
      return full;
    }
    try {
      mkdirSync(dirname(full.value), { recursive: true });
      writeFileSync(full.value, text, "utf8");
      return ok(str.len(text));
    } catch {
      return err("IO_ERROR");
    }
  }
  listFiles(dir: string): Result<readonly string[], FsError> {
    const full = this.#full(dir);
    if (full.kind === "err") {
      return full;
    }
    if (!existsSync(full.value)) {
      return err("NOT_FOUND");
    }
    if (!statSync(full.value).isDirectory()) {
      return err("NOT_A_DIR");
    }
    const out: string[] = [];
    const walk = (abs: string, rel: string): void => {
      for (const entry of readdirSync(abs, { withFileTypes: true })) {
        const childRel = rel === "" ? entry.name : `${rel}/${entry.name}`;
        if (entry.isDirectory()) {
          walk(join(abs, entry.name), childRel);
        } else if (entry.isFile()) {
          out.push(childRel);
        }
      }
    };
    walk(full.value, "");
    return ok(out.sort(compareCodePoints));
  }
}

export type Table<T> = {
  readonly name: string;
  readonly row: Desc;
  readonly types: Types;
  readonly _row?: T;
};

export function table<T>(name: string, row: Desc, types: Types): Table<T> {
  if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(name)) {
    panic(`bad table name ${name}`);
  }
  return { name, row, types };
}

export class Db {
  readonly #db: Database;
  readonly #ready = new Set<string>();
  constructor(db: Database) {
    this.#db = db;
  }
  #ensure<T>(t: Table<T>): void {
    if (!this.#ready.has(t.name)) {
      this.#db.run(
        `CREATE TABLE IF NOT EXISTS "${t.name}" (id TEXT PRIMARY KEY, data TEXT NOT NULL)`,
      );
      this.#ready.add(t.name);
    }
  }
  #decode<T>(t: Table<T>, data: string): T {
    return fromJs(JSON.parse(data), t.row, t.types) as T;
  }
  #encode<T>(t: Table<T>, row: T): [string, string] {
    const plain = toJs(row, t.row, t.types) as Record<string, unknown>;
    return [String(plain.id), JSON.stringify(plain)];
  }
  get<T>(t: Table<T>, id: string): Option<T> {
    this.#ensure(t);
    const r = this.#db.query(`SELECT data FROM "${t.name}" WHERE id = ?`).get(id) as {
      data: string;
    } | null;
    return r === null ? none() : some(this.#decode(t, r.data));
  }
  all<T>(t: Table<T>): readonly T[] {
    this.#ensure(t);
    const rows = this.#db.query(`SELECT data FROM "${t.name}" ORDER BY id`).all() as {
      data: string;
    }[];
    return rows.map((r) => this.#decode(t, r.data));
  }
  insert<T>(t: Table<T>, row: T): Result<T, DbError> {
    this.#ensure(t);
    const [id, data] = this.#encode(t, row);
    if (this.#db.query(`SELECT 1 FROM "${t.name}" WHERE id = ?`).get(id) !== null) {
      return err("DUPLICATE_ID");
    }
    this.#db.query(`INSERT INTO "${t.name}" (id, data) VALUES (?, ?)`).run(id, data);
    return ok(row);
  }
  update<T>(t: Table<T>, row: T): Result<T, DbError> {
    this.#ensure(t);
    const [id, data] = this.#encode(t, row);
    const res = this.#db.query(`UPDATE "${t.name}" SET data = ? WHERE id = ?`).run(data, id);
    return res.changes === 0 ? err("NOT_FOUND") : ok(row);
  }
}

export class Rand {
  uuid(): string {
    return randomUUID();
  }
}

export class Clock {
  nowMs(): number {
    return Date.now();
  }
}

// Child process that performs one GET and prints a JSON line; keeps every capability call synchronous.
const NET_GET_SCRIPT = `
const url = process.argv[process.argv.length - 1];
try {
  const r = await fetch(url, { redirect: "follow", signal: AbortSignal.timeout(10000) });
  console.log(JSON.stringify({ status: r.status, body: await r.text() }));
} catch (e) {
  console.log(JSON.stringify({ error: e instanceof Error && e.name === "TimeoutError" ? "TIMEOUT" : "NETWORK_ERROR" }));
}
`;

export class Net {
  get(url: string): Result<NetResponse, NetError> {
    if (!URL.canParse(url)) {
      return err("INVALID_URL");
    }
    const proto = new URL(url).protocol;
    if (proto !== "http:" && proto !== "https:") {
      return err("INVALID_URL");
    }
    const r = spawnSync([process.execPath, "-e", NET_GET_SCRIPT, url], { timeout: 15000 });
    if (r.exitCode === null) {
      return err("TIMEOUT");
    }
    let out: unknown = null;
    try {
      out = JSON.parse(r.stdout.toString());
    } catch {
      return err("NETWORK_ERROR");
    }
    if (isPlainObject(out) && typeof out.status === "number" && typeof out.body === "string") {
      return ok({ status: out.status, body: out.body });
    }
    return err(isPlainObject(out) && out.error === "TIMEOUT" ? "TIMEOUT" : "NETWORK_ERROR");
  }
}

// ---------- entry points ----------

export type FnMeta = {
  readonly params: readonly { readonly name: string; readonly type: Desc }[];
  readonly ret: Desc;
  readonly call: (args: readonly unknown[]) => unknown;
};
/** What a generated module exports as `__mmx`: its runtime copy, type table and exported functions. */
export type ModuleMeta = {
  readonly rt: Runtime;
  readonly types: Types;
  readonly fns: Readonly<Record<string, FnMeta>>;
};
export type Caps = {
  readonly fs?: Fs;
  readonly db?: Db;
  readonly rand?: Rand;
  readonly clock?: Clock;
  readonly net?: Net;
};
export type Outcome =
  | { readonly ok: true; readonly value: unknown }
  | { readonly ok: false; readonly code: string };

function capFor(c: string, caps: Caps): unknown {
  const v =
    c === "Fs"
      ? caps.fs
      : c === "Db"
        ? caps.db
        : c === "Rand"
          ? caps.rand
          : c === "Clock"
            ? caps.clock
            : caps.net;
  return v ?? panic(`capability ${c} was not provided`);
}

function errorCode(e: unknown): string {
  if (typeof e === "string") {
    return e;
  }
  if (isPlainObject(e) && typeof e.code === "string") {
    return e.code;
  }
  return JSON.stringify(e);
}

/** Calls an exported function with named plain-JS arguments; Result errors become `{ ok: false, code }`. */
export function callExport(
  meta: ModuleMeta,
  name: string,
  args: Readonly<Record<string, unknown>>,
  caps: Caps,
): Outcome {
  const fn = meta.fns[name] ?? panic(`no exported function ${name}`);
  const values = fn.params.map((p) =>
    p.type.t === "cap" ? capFor(p.type.c, caps) : fromJs(args[p.name] ?? null, p.type, meta.types),
  );
  const out = fn.call(values);
  const r = deref(fn.ret, meta.types);
  if (r.t === "res") {
    const res = out as Result<unknown, unknown>;
    return res.kind === "ok"
      ? { ok: true, value: toJs(res.value, r.ok, meta.types) }
      : { ok: false, code: errorCode(toJs(res.error, r.err, meta.types)) };
  }
  return { ok: true, value: toJs(out, fn.ret, meta.types) };
}

export function runMain(meta: ModuleMeta, cli: Cli, caps: Caps): Exit {
  const fn = meta.fns.main ?? panic("no exported function main");
  const values = fn.params.map((p) => (p.type.t === "cap" ? capFor(p.type.c, caps) : cli));
  return fn.call(values) as Exit;
}

export async function handleFetch(meta: ModuleMeta, req: Request, caps: Caps): Promise<Response> {
  const fn = meta.fns.handle ?? panic("no exported function handle");
  const url = new URL(req.url);
  const query = new Map<string, string>();
  for (const [k, v] of url.searchParams) {
    query.set(k, v);
  }
  const hreq: HttpRequest = {
    method: req.method,
    path: url.pathname,
    query,
    body: await req.text(),
  };
  const values = fn.params.map((p) => (p.type.t === "cap" ? capFor(p.type.c, caps) : hreq));
  const res = fn.call(values) as HttpResponse;
  return new Response(JSON.stringify(jsonToJs(res.body)), {
    status: res.status,
    headers: { "content-type": "application/json" },
  });
}

export function parseArgv(argv: readonly string[]): Cli {
  const args: string[] = [];
  const flags = new Map<string, string>();
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i] ?? "";
    if (a.startsWith("--")) {
      const eq = a.indexOf("=");
      if (eq >= 0) {
        flags.set(a.slice(2, eq), a.slice(eq + 1));
      } else {
        flags.set(a.slice(2), argv[i + 1] ?? "");
        i++;
      }
    } else {
      args.push(a);
    }
  }
  return { args, flags };
}

/** `mmx run`: main (CLI), handle (HTTP server), or `<function> '<json args>'`. Returns the exit code. */
/** Runs the entry; a panic prints `mmx: <message>` to stderr and exits with 101 (as natively). */
export function runEntry(meta: ModuleMeta, argv: readonly string[], cwd: string): number {
  try {
    return runEntryUnchecked(meta, argv, cwd);
  } catch (e) {
    if (e instanceof MmxPanic) {
      process.stderr.write(`${e.message}\n`);
      return 101;
    }
    throw e;
  }
}

function runEntryUnchecked(meta: ModuleMeta, argv: readonly string[], cwd: string): number {
  const caps: Caps = { fs: new Fs(cwd), rand: new Rand(), clock: new Clock(), net: new Net() };
  const main = meta.fns.main;
  if (main !== undefined && main.params.length === 0) {
    process.stdout.write(`${String(main.call([]))}\n`);
    return 0;
  }
  if (meta.fns.main !== undefined) {
    const cli = parseArgv(argv);
    // A `db: Db` parameter gets the `--db` file (default: in memory), as for `handle`.
    const wantsDb = meta.fns.main.params.some((p) => p.type.t === "cap" && p.type.c === "Db");
    const withDb: Caps = wantsDb
      ? { ...caps, db: new Db(new Database(cli.flags.get("db") ?? ":memory:")) }
      : caps;
    const exit = runMain(meta, cli, withDb);
    process.stdout.write(exit.stdout);
    process.stderr.write(exit.stderr);
    return exit.code;
  }
  if (meta.fns.handle !== undefined) {
    const cli = parseArgv(argv);
    const port = Number(cli.flags.get("port") ?? "8080");
    const withDb: Caps = { ...caps, db: new Db(new Database(cli.flags.get("db") ?? ":memory:")) };
    const server = Bun.serve({ port, fetch: (req) => handleFetch(meta, req, withDb) });
    process.stdout.write(`listening on http://localhost:${server.port}\n`);
    return -1;
  }
  const [name, argText] = argv;
  if (name === undefined || meta.fns[name] === undefined) {
    const names = Object.keys(meta.fns).join(", ");
    process.stderr.write(
      `usage: mmx run <file> <function> '<json args>'   (functions: ${names})\n`,
    );
    return 2;
  }
  let parsed: unknown;
  try {
    parsed = JSON.parse(argText ?? "{}");
  } catch {
    process.stderr.write('arguments must be a JSON object, e.g. \'{"text":"a b","limit":2}\'\n');
    return 2;
  }
  const outcome = callExport(meta, name, isPlainObject(parsed) ? parsed : {}, caps);
  process.stdout.write(`${JSON.stringify(outcome)}\n`);
  return outcome.ok ? 0 : 1;
}

/** The entry helpers and capability classes, reached through `__mmx.rt` by hosts (tests, tools). */
export type Runtime = {
  readonly callExport: typeof callExport;
  readonly runMain: typeof runMain;
  readonly handleFetch: typeof handleFetch;
  readonly Fs: typeof Fs;
  readonly Db: typeof Db;
  readonly Rand: typeof Rand;
  readonly Clock: typeof Clock;
  readonly Net: typeof Net;
};

export const runtime: Runtime = { callExport, runMain, handleFetch, Fs, Db, Rand, Clock, Net };

// ---------- tests (`mmx test`) ----------

function showValue(v: unknown, d: Desc, types: Types): string {
  try {
    return JSON.stringify(toJs(v, d, types)) ?? String(v);
  } catch {
    return String(v);
  }
}

export function assertEqual<T>(actual: T, expected: T, d: Desc, types: Types, at: string): Check {
  return equals(actual, expected)
    ? { ok: true, message: "", at }
    : {
        ok: false,
        message: `assertEqual: 기대 ${showValue(expected, d, types)}, 실제 ${showValue(actual, d, types)}`,
        at,
      };
}

export function assertTrue(cond: boolean, at: string): Check {
  return cond
    ? { ok: true, message: "", at }
    : { ok: false, message: "assertTrue: 조건이 거짓입니다", at };
}

function oneLine(s: string): string {
  return s.replaceAll("\\", "\\\\").replaceAll("\t", "\\t").replaceAll("\n", "\\n");
}

/**
 * Runs the tests of one file and prints one line per event, read by `mmx test`:
 * `PASS\tname`, `FAIL\tname`, then `AT\tmodule:line:col\tmessage` per failed check.
 * A runtime stop (int overflow, division by zero) fails the test with `AT\t\tmessage`.
 */
export function runTests(tests: Tests): number {
  let failed = 0;
  for (const [name, fn] of tests) {
    let checks: readonly Check[];
    try {
      checks = fn();
    } catch (e) {
      failed++;
      const msg = e instanceof Error ? e.message : String(e);
      process.stdout.write(`FAIL\t${name}\nAT\t\t${oneLine(`실행 중 멈춤: ${msg}`)}\n`);
      continue;
    }
    const bad = checks.filter((c) => !c.ok);
    if (bad.length === 0) {
      process.stdout.write(`PASS\t${name}\n`);
      continue;
    }
    failed++;
    process.stdout.write(`FAIL\t${name}\n`);
    for (const c of bad) {
      process.stdout.write(`AT\t${c.at}\t${oneLine(c.message)}\n`);
    }
  }
  return failed;
}

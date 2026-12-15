// marmot: TS syntax, no async/Promise/npm
// Intent: see intent.md. Tests: main.test.marmot.ts. Receipt of the last verified build: VERIFIED.md.

export type ConfigError = { path: string; code: string };
export type CheckResult = { valid: boolean; errors: ConfigError[] };

function codePoints(s: string): int[] {
  return str.chars(s).map((c: string): int => c.codePointAt(0) ?? 0);
}

// Compares two strings by Unicode code point order.
export function compareCodePoints(a: string, b: string): int {
  const xs = codePoints(a);
  const ys = codePoints(b);
  const n = Math.min(xs.length, ys.length);
  for (const i of range(0, n)) {
    const x = xs[i] ?? 0;
    const y = ys[i] ?? 0;
    if (x < y) {
      return -1;
    }
    if (x > y) {
      return 1;
    }
  }
  if (xs.length < ys.length) {
    return -1;
  }
  if (xs.length > ys.length) {
    return 1;
  }
  return 0;
}

function done(errors: ConfigError[]): CheckResult {
  return { valid: errors.length === 0, errors: errors };
}

function checkName(v: Json | undefined): ConfigError[] {
  if (v === undefined) {
    return [{ path: "name", code: "MISSING_FIELD" }];
  }
  if (v.kind !== "string") {
    return [{ path: "name", code: "WRONG_TYPE" }];
  }
  if (v.value.trim() === "") {
    return [{ path: "name", code: "EMPTY_STRING" }];
  }
  return [];
}

function checkPort(v: Json | undefined): ConfigError[] {
  if (v === undefined) {
    return [{ path: "port", code: "MISSING_FIELD" }];
  }
  if (v.kind !== "number") {
    return [{ path: "port", code: "WRONG_TYPE" }];
  }
  if (!Number.isInteger(v.value)) {
    return [{ path: "port", code: "NOT_INTEGER" }];
  }
  if (v.value < 1 || v.value > 65535) {
    return [{ path: "port", code: "OUT_OF_RANGE" }];
  }
  return [];
}

function checkTags(v: Json | undefined): ConfigError[] {
  if (v === undefined) {
    return [];
  }
  if (v.kind !== "array") {
    return [{ path: "tags", code: "WRONG_TYPE" }];
  }
  const errors: ConfigError[] = [];
  v.items.forEach((item: Json, i: int): void => {
    if (item.kind !== "string") {
      errors.push({ path: `tags.${i}`, code: "WRONG_TYPE" });
    }
  });
  return errors;
}

export function check_config(text: string): Result<CheckResult, "INVALID_JSON"> {
  const parsed = json.parse(text);
  if (parsed.kind === "err") {
    return ok(done([{ path: "", code: "INVALID_JSON" }]));
  }
  const doc = parsed.value;
  if (doc.kind !== "object") {
    return ok(done([{ path: "", code: "NOT_OBJECT" }]));
  }
  const fields = doc.fields;
  const unknown = map
    .keys(fields)
    .filter((k: string): boolean => k !== "name" && k !== "port" && k !== "tags")
    .toSorted((a: string, b: string): number => compareCodePoints(a, b))
    .map((k: string): ConfigError => ({ path: k, code: "UNKNOWN_FIELD" }));
  const errors = [
    ...checkName(fields.get("name")),
    ...checkPort(fields.get("port")),
    ...checkTags(fields.get("tags")),
    ...unknown,
  ];
  return ok(done(errors));
}

// marmot: TS syntax, no async/Promise/npm
// Intent: see intent.md. Tests: main.test.marmot.ts.

export type ConfigError = { path: string; code: string };
export type Report = { valid: boolean; errors: ConfigError[] };

function codePoints(s: string): int[] {
  const out: int[] = [];
  for (const ch of s) {
    out.push(ch.codePointAt(0) ?? 0);
  }
  return out;
}

function compareCodePoints(a: string, b: string): number {
  const x = codePoints(a);
  const y = codePoints(b);
  const n = Math.min(x.length, y.length);
  for (let i = 0; i < n; i++) {
    if (x[i] !== y[i]) {
      return x[i] < y[i] ? -1 : 1;
    }
  }
  return x.length - y.length;
}

function report(errors: ConfigError[]): Report {
  return { valid: errors.length === 0, errors: errors };
}

export function check_config(text: string): Result<Report, "INVALID_JSON"> {
  const parsed = json.fromStr(text);
  if (parsed.kind !== "ok") {
    return ok(report([{ path: "", code: "INVALID_JSON" }]));
  }
  const root = parsed.value;
  if (root.kind !== "object") {
    return ok(report([{ path: "", code: "NOT_OBJECT" }]));
  }
  const fields = root.fields;
  const errors: ConfigError[] = [];

  const name = fields.get("name");
  if (name === undefined) {
    errors.push({ path: "name", code: "MISSING_FIELD" });
  } else if (name.kind !== "string") {
    errors.push({ path: "name", code: "WRONG_TYPE" });
  } else if (name.value.trim() === "") {
    errors.push({ path: "name", code: "EMPTY_STRING" });
  }

  const port = fields.get("port");
  if (port === undefined) {
    errors.push({ path: "port", code: "MISSING_FIELD" });
  } else if (port.kind !== "number") {
    errors.push({ path: "port", code: "WRONG_TYPE" });
  } else if (!Number.isInteger(port.value)) {
    errors.push({ path: "port", code: "NOT_INTEGER" });
  } else if (port.value < 1 || port.value > 65535) {
    errors.push({ path: "port", code: "OUT_OF_RANGE" });
  }

  const tags = fields.get("tags");
  if (tags !== undefined) {
    if (tags.kind !== "array") {
      errors.push({ path: "tags", code: "WRONG_TYPE" });
    } else {
      for (let i = 0; i < tags.items.length; i++) {
        if (tags.items[i].kind !== "string") {
          errors.push({ path: `tags.${i}`, code: "WRONG_TYPE" });
        }
      }
    }
  }

  const unknown: string[] = [];
  for (const key of fields.keys()) {
    if (key !== "name" && key !== "port" && key !== "tags") {
      unknown.push(key);
    }
  }
  unknown.sort(compareCodePoints);
  for (const key of unknown) {
    errors.push({ path: key, code: "UNKNOWN_FIELD" });
  }

  return ok(report(errors));
}

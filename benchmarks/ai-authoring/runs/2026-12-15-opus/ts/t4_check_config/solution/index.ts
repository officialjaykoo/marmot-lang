export interface ConfigError {
  path: string;
  code: string;
}

export interface CheckResult {
  valid: boolean;
  errors: ConfigError[];
}

function compareCodePoints(a: string, b: string): number {
  const ca = Array.from(a);
  const cb = Array.from(b);
  const n = Math.min(ca.length, cb.length);
  for (let i = 0; i < n; i++) {
    const x = ca[i]?.codePointAt(0) ?? 0;
    const y = cb[i]?.codePointAt(0) ?? 0;
    if (x !== y) return x - y;
  }
  return ca.length - cb.length;
}

function result(errors: ConfigError[]): CheckResult {
  return { valid: errors.length === 0, errors };
}

export function check_config(args: { text: string }): CheckResult {
  let doc: unknown;
  try {
    doc = JSON.parse(args.text);
  } catch {
    return result([{ path: "", code: "INVALID_JSON" }]);
  }
  if (typeof doc !== "object" || doc === null || Array.isArray(doc)) {
    return result([{ path: "", code: "NOT_OBJECT" }]);
  }
  const obj = doc as Record<string, unknown>;
  const has = (k: string): boolean => Object.prototype.hasOwnProperty.call(obj, k);
  const errors: ConfigError[] = [];

  if (!has("name")) {
    errors.push({ path: "name", code: "MISSING_FIELD" });
  } else {
    const name = obj["name"];
    if (typeof name !== "string") errors.push({ path: "name", code: "WRONG_TYPE" });
    else if (name.trim() === "") errors.push({ path: "name", code: "EMPTY_STRING" });
  }

  if (!has("port")) {
    errors.push({ path: "port", code: "MISSING_FIELD" });
  } else {
    const port = obj["port"];
    if (typeof port !== "number") errors.push({ path: "port", code: "WRONG_TYPE" });
    else if (!Number.isInteger(port)) errors.push({ path: "port", code: "NOT_INTEGER" });
    else if (port < 1 || port > 65535) errors.push({ path: "port", code: "OUT_OF_RANGE" });
  }

  if (has("tags")) {
    const tags = obj["tags"];
    if (!Array.isArray(tags)) {
      errors.push({ path: "tags", code: "WRONG_TYPE" });
    } else {
      tags.forEach((t: unknown, i: number) => {
        if (typeof t !== "string") errors.push({ path: `tags.${i}`, code: "WRONG_TYPE" });
      });
    }
  }

  const unknownKeys = Object.keys(obj)
    .filter((k) => k !== "name" && k !== "port" && k !== "tags")
    .sort(compareCodePoints);
  for (const k of unknownKeys) errors.push({ path: k, code: "UNKNOWN_FIELD" });

  return result(errors);
}

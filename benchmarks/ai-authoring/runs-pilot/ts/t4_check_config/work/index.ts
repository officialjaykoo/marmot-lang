type ConfigError = { path: string; code: string };
type CheckResult = { valid: boolean; errors: ConfigError[] };

function result(errors: ConfigError[]): CheckResult {
  return { valid: errors.length === 0, errors };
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

export async function check_config(args: { text: string }): Promise<CheckResult> {
  let parsed: unknown;
  try {
    parsed = JSON.parse(args.text);
  } catch {
    return result([{ path: "", code: "INVALID_JSON" }]);
  }
  if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
    return result([{ path: "", code: "NOT_OBJECT" }]);
  }
  const obj: Record<string, unknown> = parsed as Record<string, unknown>;
  const has = (k: string): boolean => Object.prototype.hasOwnProperty.call(obj, k);
  const errors: ConfigError[] = [];

  if (!has("name")) {
    errors.push({ path: "name", code: "MISSING_FIELD" });
  } else {
    const v = obj["name"];
    if (typeof v !== "string") errors.push({ path: "name", code: "WRONG_TYPE" });
    else if (v.trim() === "") errors.push({ path: "name", code: "EMPTY_STRING" });
  }

  if (!has("port")) {
    errors.push({ path: "port", code: "MISSING_FIELD" });
  } else {
    const v = obj["port"];
    if (typeof v !== "number") errors.push({ path: "port", code: "WRONG_TYPE" });
    else if (!Number.isInteger(v)) errors.push({ path: "port", code: "NOT_INTEGER" });
    else if (v < 1 || v > 65535) errors.push({ path: "port", code: "OUT_OF_RANGE" });
  }

  if (has("tags")) {
    const v = obj["tags"];
    if (!Array.isArray(v)) {
      errors.push({ path: "tags", code: "WRONG_TYPE" });
    } else {
      for (let i = 0; i < v.length; i++) {
        if (typeof v[i] !== "string") errors.push({ path: `tags.${i}`, code: "WRONG_TYPE" });
      }
    }
  }

  const known = new Set(["name", "port", "tags"]);
  const unknown = Object.keys(obj)
    .filter((k) => !known.has(k))
    .sort(compareCodePoints);
  for (const k of unknown) errors.push({ path: k, code: "UNKNOWN_FIELD" });

  return result(errors);
}

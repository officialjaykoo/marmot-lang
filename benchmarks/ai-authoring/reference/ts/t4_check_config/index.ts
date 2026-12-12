type ConfigError = { path: string; code: string };

function compareCodePoints(a: string, b: string): number {
  const left = Array.from(a, (ch) => ch.codePointAt(0) ?? 0);
  const right = Array.from(b, (ch) => ch.codePointAt(0) ?? 0);
  for (let i = 0; i < Math.min(left.length, right.length); i += 1) {
    const diff = (left[i] ?? 0) - (right[i] ?? 0);
    if (diff !== 0) {
      return diff;
    }
  }
  return left.length - right.length;
}

function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function nameError(cfg: Record<string, unknown>): ConfigError[] {
  if (!("name" in cfg)) {
    return [{ path: "name", code: "MISSING_FIELD" }];
  }
  const name = cfg.name;
  if (typeof name !== "string") {
    return [{ path: "name", code: "WRONG_TYPE" }];
  }
  return name.trim() === "" ? [{ path: "name", code: "EMPTY_STRING" }] : [];
}

function portError(cfg: Record<string, unknown>): ConfigError[] {
  if (!("port" in cfg)) {
    return [{ path: "port", code: "MISSING_FIELD" }];
  }
  const port = cfg.port;
  if (typeof port !== "number") {
    return [{ path: "port", code: "WRONG_TYPE" }];
  }
  if (!Number.isInteger(port)) {
    return [{ path: "port", code: "NOT_INTEGER" }];
  }
  return port < 1 || port > 65535 ? [{ path: "port", code: "OUT_OF_RANGE" }] : [];
}

function tagErrors(cfg: Record<string, unknown>): ConfigError[] {
  if (!("tags" in cfg)) {
    return [];
  }
  const tags = cfg.tags;
  if (!Array.isArray(tags)) {
    return [{ path: "tags", code: "WRONG_TYPE" }];
  }
  const errors: ConfigError[] = [];
  tags.forEach((item: unknown, index) => {
    if (typeof item !== "string") {
      errors.push({ path: `tags.${index}`, code: "WRONG_TYPE" });
    }
  });
  return errors;
}

export async function check_config(args: {
  text: string;
}): Promise<{ valid: boolean; errors: ConfigError[] }> {
  let parsed: unknown;
  try {
    parsed = JSON.parse(args.text);
  } catch {
    return { valid: false, errors: [{ path: "", code: "INVALID_JSON" }] };
  }
  if (!isObject(parsed)) {
    return { valid: false, errors: [{ path: "", code: "NOT_OBJECT" }] };
  }
  const known = new Set(["name", "port", "tags"]);
  const unknown = Object.keys(parsed)
    .filter((key) => !known.has(key))
    .sort(compareCodePoints)
    .map((key) => ({ path: key, code: "UNKNOWN_FIELD" }));
  const errors = [...nameError(parsed), ...portError(parsed), ...tagErrors(parsed), ...unknown];
  return { valid: errors.length === 0, errors };
}

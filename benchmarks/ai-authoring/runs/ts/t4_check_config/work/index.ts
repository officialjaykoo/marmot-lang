interface ConfigError {
  path: string;
  code: string;
}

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

function result(errors: ConfigError[]): { valid: boolean; errors: ConfigError[] } {
  return { valid: errors.length === 0, errors };
}

export async function check_config(args: {
  text: string;
}): Promise<{ valid: boolean; errors: ConfigError[] }> {
  let parsed: unknown;
  try {
    parsed = JSON.parse(args.text);
  } catch {
    return result([{ path: "", code: "INVALID_JSON" }]);
  }
  if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
    return result([{ path: "", code: "NOT_OBJECT" }]);
  }
  const obj = parsed as Record<string, unknown>;
  const has = (key: string): boolean => Object.prototype.hasOwnProperty.call(obj, key);
  const errors: ConfigError[] = [];

  if (!has("name")) {
    errors.push({ path: "name", code: "MISSING_FIELD" });
  } else {
    const name = obj["name"];
    if (typeof name !== "string") {
      errors.push({ path: "name", code: "WRONG_TYPE" });
    } else if (name.trim() === "") {
      errors.push({ path: "name", code: "EMPTY_STRING" });
    }
  }

  if (!has("port")) {
    errors.push({ path: "port", code: "MISSING_FIELD" });
  } else {
    const port = obj["port"];
    if (typeof port !== "number") {
      errors.push({ path: "port", code: "WRONG_TYPE" });
    } else if (!Number.isInteger(port)) {
      errors.push({ path: "port", code: "NOT_INTEGER" });
    } else if (port < 1 || port > 65535) {
      errors.push({ path: "port", code: "OUT_OF_RANGE" });
    }
  }

  if (has("tags")) {
    const tags = obj["tags"];
    if (!Array.isArray(tags)) {
      errors.push({ path: "tags", code: "WRONG_TYPE" });
    } else {
      tags.forEach((item: unknown, index: number) => {
        if (typeof item !== "string") {
          errors.push({ path: `tags.${index}`, code: "WRONG_TYPE" });
        }
      });
    }
  }

  const unknownKeys = Object.keys(obj)
    .filter((key) => key !== "name" && key !== "port" && key !== "tags")
    .sort(compareCodePoints);
  for (const key of unknownKeys) {
    errors.push({ path: key, code: "UNKNOWN_FIELD" });
  }

  return result(errors);
}

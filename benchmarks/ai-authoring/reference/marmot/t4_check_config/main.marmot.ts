// marmot: TS syntax, no async/Promise/npm
type Problem = { path: string; code: string };
type Report = { valid: boolean; errors: Problem[] };

function report(errors: Problem[]): Result<Report, "NEVER"> {
  return ok({ valid: errors.length === 0, errors });
}

export function check_config(text: string): Result<Report, "NEVER"> {
  const parsed = json.parse(text);
  if (parsed.kind === "err") return report([{ path: "", code: "INVALID_JSON" }]);
  const doc = parsed.value;
  if (doc.kind !== "object") return report([{ path: "", code: "NOT_OBJECT" }]);
  const fields = doc.fields;
  const errors: Problem[] = [];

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
      tags.items.forEach((item, i) => {
        if (item.kind !== "string") errors.push({ path: `tags.${i}`, code: "WRONG_TYPE" });
      });
    }
  }

  const unknown = map.keys(fields).filter((k) => k !== "name" && k !== "port" && k !== "tags");
  for (const k of unknown.toSorted((a, b) => str.compare(a, b))) {
    errors.push({ path: k, code: "UNKNOWN_FIELD" });
  }
  return report(errors);
}

// t4 check_config: inspect unvalidated JSON text and list problems in a fixed order.
type Problem = { path: string; code: string };
type Report = { valid: boolean; errors: Problem[] };

function report(errors: Problem[]): Report {
  return { valid: errors.length === 0, errors };
}

function nameProblem(v: Option<Json>): Option<string> {
  if (v.kind === "none") return some("MISSING_FIELD");
  const j = v.value;
  if (j.kind !== "string") return some("WRONG_TYPE");
  if (j.value.trim() === "") return some("EMPTY_STRING");
  return none();
}

function portProblem(v: Option<Json>): Option<string> {
  if (v.kind === "none") return some("MISSING_FIELD");
  const j = v.value;
  if (j.kind !== "number") return some("WRONG_TYPE");
  const n = floatToInt(j.value);
  if (n.kind === "none") return some("NOT_INTEGER");
  if (n.value < 1 || n.value > 65535) return some("OUT_OF_RANGE");
  return none();
}

export function check_config(text: string): Report {
  const parsed = json.parse(text);
  if (parsed.kind === "err") {
    return report([{ path: "", code: "INVALID_JSON" }]);
  }
  const doc = parsed.value;
  if (doc.kind !== "object") {
    return report([{ path: "", code: "NOT_OBJECT" }]);
  }
  let errors: Problem[] = [];
  const name = nameProblem(doc.fields.get("name"));
  if (name.kind === "some") {
    errors = [...errors, { path: "name", code: name.value }];
  }
  const port = portProblem(doc.fields.get("port"));
  if (port.kind === "some") {
    errors = [...errors, { path: "port", code: port.value }];
  }
  const tags = doc.fields.get("tags");
  if (tags.kind === "some") {
    const list = tags.value;
    if (list.kind !== "array") {
      errors = [...errors, { path: "tags", code: "WRONG_TYPE" }];
    } else {
      let i = 0;
      for (const item of list.items) {
        if (item.kind !== "string") {
          errors = [...errors, { path: `tags.${i}`, code: "WRONG_TYPE" }];
        }
        i = i + 1;
      }
    }
  }
  const unknown = map
    .keys(doc.fields)
    .filter((k) => k !== "name" && k !== "port" && k !== "tags")
    .toSorted((a, b) => str.compare(a, b));
  for (const key of unknown) {
    errors = [...errors, { path: key, code: "UNKNOWN_FIELD" }];
  }
  return report(errors);
}

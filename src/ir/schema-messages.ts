import type { ZodErrorMap, ZodIssueOptionalMessage } from "zod";

/**
 * MMX-E001 schema message catalog (docs/spec/02 section 2.4, docs/spec/06-self-hosting.md S0.3).
 * The text is owned by the compiler, so a self-hosted compiler can reproduce it byte for byte. It was
 * chosen to equal the messages `mmx` printed before S0.3, so existing diagnostics did not change.
 * Messages a schema declares itself (e.g. the node ID pattern) are kept as written.
 */
function quoteValues(values: readonly unknown[], separator: string): string {
  return values
    .map((value) => (typeof value === "string" ? `'${value}'` : String(value)))
    .join(separator);
}

function describeBound(
  kind: "min" | "max",
  type: string,
  bound: number | bigint,
  inclusive: boolean,
  exact: boolean | undefined,
): string {
  if (type === "array" || type === "string") {
    const unit = type === "array" ? "element(s)" : "character(s)";
    const subject = type === "array" ? "Array" : "String";
    let relation: string;
    if (exact) {
      relation = "exactly";
    } else if (kind === "min") {
      relation = inclusive ? "at least" : type === "array" ? "more than" : "over";
    } else {
      relation = inclusive ? "at most" : type === "array" ? "less than" : "under";
    }
    return `${subject} must contain ${relation} ${bound} ${unit}`;
  }
  if (type === "number") {
    if (kind === "min") {
      const relation = exact
        ? "exactly equal to "
        : inclusive
          ? "greater than or equal to "
          : "greater than ";
      return `Number must be ${relation}${bound}`;
    }
    const relation = exact ? "exactly" : inclusive ? "less than or equal to" : "less than";
    return `Number must be ${relation} ${bound}`;
  }
  // Date, bigint, and set bounds are not used by MMX-IR schemas.
  return "Invalid input";
}

export function describeSchemaIssue(issue: ZodIssueOptionalMessage): string {
  switch (issue.code) {
    case "invalid_type":
      return issue.received === "undefined"
        ? "Required"
        : `Expected ${issue.expected}, received ${issue.received}`;
    case "invalid_literal":
      return `Invalid literal value, expected ${JSON.stringify(issue.expected)}`;
    case "unrecognized_keys":
      return `Unrecognized key(s) in object: ${quoteValues(issue.keys, ", ")}`;
    case "invalid_union_discriminator":
      return `Invalid discriminator value. Expected ${quoteValues(issue.options, " | ")}`;
    case "invalid_enum_value":
      return `Invalid enum value. Expected ${quoteValues(issue.options, " | ")}, received '${String(issue.received)}'`;
    case "invalid_string":
      if (typeof issue.validation === "string") {
        return issue.validation === "regex" ? "Invalid" : `Invalid ${issue.validation}`;
      }
      return "Invalid input";
    case "too_small":
      return describeBound("min", issue.type, issue.minimum, issue.inclusive, issue.exact);
    case "too_big":
      return describeBound("max", issue.type, issue.maximum, issue.inclusive, issue.exact);
    default:
      // invalid_union, custom, and kinds MMX-IR schemas cannot raise.
      return "Invalid input";
  }
}

/** Contextual error map passed to every MMX-IR `safeParse` call. */
export const mmxSchemaErrorMap: ZodErrorMap = (issue) => ({ message: describeSchemaIssue(issue) });

// M15 (docs/spec/06-self-hosting.md G7): folder namespaces. A document in a subfolder of its kind
// folder (`ir/fns/verifier/check_expr.mmx.json`) has the qualified name `verifier/check_expr`;
// one directly in the kind folder keeps its plain id. References (`call.fn`, `map.fn`,
// `reduce.fn`, `{ "type": "ref", "name" }`) always use the full qualified name.

/** A namespace folder name. */
export const NAMESPACE_SEGMENT_REGEX = /^[a-z][a-z0-9_]{0,48}$/;

/** `segment/.../id`, or a plain id. */
export const QUALIFIED_NAME_REGEX = /^(?:[a-z][a-z0-9_]{0,48}\/)*[a-z][a-z0-9_]{1,48}$/;

/** The folders between `ir/<kind folder>/` and the file, joined with `/` ("" for none). */
export function namespaceOf(relPath: string): string {
  const parts = relPath.split("/");
  return parts[0] === "ir" && parts.length > 3 ? parts.slice(2, -1).join("/") : "";
}

/** The name other documents use for a document's `id`. */
export function qualifiedName(relPath: string, id: string): string {
  const ns = namespaceOf(relPath);
  return ns === "" ? id : `${ns}/${id}`;
}

/** The namespace part of a qualified name ("" for a plain id). */
export function namespaceOfName(name: string): string {
  const at = name.lastIndexOf("/");
  return at < 0 ? "" : name.slice(0, at);
}

/** A TypeScript identifier for a qualified name: `verifier/check_expr` -> `verifier$check_expr`. */
export function nameIdent(name: string): string {
  return name.split("/").join("$");
}

/** A generated file stem for a qualified name: `verifier/check_expr` -> `verifier.check_expr`. */
export function nameFileStem(name: string): string {
  return name.split("/").join(".");
}

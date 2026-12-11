import { normalizePosixPath } from "./paths.ts";

/** Source map comment placed above generated code: `// @mmx-node: <ir file>#<node id>`. */
export function makeNodeMarker(irFile: string, nodeId: string): string {
  return `// @mmx-node: ${normalizePosixPath(irFile)}#${nodeId}`;
}

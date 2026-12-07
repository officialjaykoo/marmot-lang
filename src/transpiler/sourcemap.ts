import { existsSync, readFileSync } from "node:fs";
import { relative, resolve } from "node:path";
import { normalizePosixPath } from "../ir/loader.ts";

export interface SourceMapLocation {
  file: string;
  node_id: string;
  source_file: string;
  source_line: number;
}

export interface MappedCompilerError {
  file: string;
  node_id: string;
  source_file: string;
  source_line: number;
  compiler_error: string;
  fix_scope: string;
}

const NODE_MARKER_REGEX = /\/\/\s*@mmx-node:\s*([^#\s]+)#([a-zA-Z0-9_]+)/;

export function makeNodeMarker(irFile: string, nodeId: string): string {
  return `// @mmx-node: ${normalizePosixPath(irFile)}#${nodeId}`;
}

export function mapGeneratedLineToMmxNode(
  generatedFilePath: string,
  lineNumber: number,
): SourceMapLocation | null {
  if (!existsSync(generatedFilePath)) {
    return null;
  }
  const content = readFileSync(generatedFilePath, "utf8");
  const lines = content.split(/\r?\n/);
  const startIdx = Math.min(Math.max(0, lineNumber - 1), lines.length - 1);

  for (let i = startIdx; i >= 0; i -= 1) {
    const line = lines[i];
    if (!line) {
      continue;
    }
    const match = NODE_MARKER_REGEX.exec(line);
    if (match?.[1] && match[2]) {
      return {
        file: normalizePosixPath(match[1]),
        node_id: match[2],
        source_file: normalizePosixPath(generatedFilePath),
        source_line: lineNumber,
      };
    }
  }
  return null;
}

export function parseCompilerAndTestErrors(output: string, rootDir: string): MappedCompilerError[] {
  const results: MappedCompilerError[] = [];
  const seen = new Set<string>();
  const absRoot = resolve(process.cwd(), rootDir);

  const tscPattern = /^([^\n(]+)\((\d+),(\d+)\):\s*(error\s+TS\d+:.*)$/gm;
  const colonPattern = /([^\s():]+\.(?:ts|tsx)):(\d+):(\d+)/g;

  const recordMatch = (rawPath: string, lineStr: string, message: string): void => {
    const lineNum = Number.parseInt(lineStr, 10);
    if (Number.isNaN(lineNum)) {
      return;
    }
    const candidateAbs = resolve(absRoot, rawPath.trim());
    const relPosix = normalizePosixPath(relative(absRoot, candidateAbs));
    const key = `${relPosix}:${lineNum}:${message}`;
    if (seen.has(key)) {
      return;
    }
    seen.add(key);

    if (relPosix.startsWith("custom/")) {
      results.push({
        file: relPosix,
        node_id: "custom",
        source_file: relPosix,
        source_line: lineNum,
        compiler_error: message,
        fix_scope: relPosix,
      });
      return;
    }

    const mapped = mapGeneratedLineToMmxNode(candidateAbs, lineNum);
    if (mapped) {
      results.push({
        file: mapped.file,
        node_id: mapped.node_id,
        source_file: relPosix,
        source_line: lineNum,
        compiler_error: message,
        fix_scope: `${mapped.file}#${mapped.node_id}`,
      });
    } else {
      results.push({
        file: relPosix,
        node_id: "unknown",
        source_file: relPosix,
        source_line: lineNum,
        compiler_error: message,
        fix_scope: relPosix,
      });
    }
  };

  let m: RegExpExecArray | null = tscPattern.exec(output);
  while (m !== null) {
    if (m[1] && m[2] && m[4]) {
      recordMatch(m[1], m[2], m[4].trim());
    }
    m = tscPattern.exec(output);
  }

  if (results.length === 0) {
    const lines = output.split(/\r?\n/);
    for (const line of lines) {
      colonPattern.lastIndex = 0;
      const cm = colonPattern.exec(line);
      if (cm?.[1] && cm[2]) {
        recordMatch(cm[1], cm[2], line.trim());
      }
    }
  }

  return results;
}

// Driver side (docs/spec/06-self-hosting.md S0.1): runs `git`, so it stays outside the compiler core.
import { normalizePosixPath } from "../core/paths.ts";

export function detectGitChangedFiles(rootDir: string): string[] {
  const proc = Bun.spawnSync(["git", "status", "--porcelain"], {
    cwd: rootDir,
    stdout: "pipe",
    stderr: "pipe",
  });
  if (proc.exitCode !== 0) {
    return [];
  }
  const out = proc.stdout.toString();
  const changed: string[] = [];
  for (const line of out.split(/\r?\n/)) {
    if (line.trim().length === 0) {
      continue;
    }
    const rawPath = line.slice(3).trim();
    const arrowIdx = rawPath.indexOf(" -> ");
    const targetPath = arrowIdx >= 0 ? rawPath.slice(arrowIdx + 4) : rawPath;
    if (targetPath.endsWith(".mmx.json")) {
      changed.push(normalizePosixPath(targetPath));
    }
  }
  return changed;
}

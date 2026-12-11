// Driver side of `mmx verify` (docs/spec/06-self-hosting.md S0.1): reads the project and, for
// `--changed`, asks git. The verification itself is the pure core function verifyLoadedProject.
import { verifyLoadedProject } from "../core/verify.ts";
import { loadMmxProject } from "../ir/loader.ts";
import type { VerifyReport } from "./diagnostics.ts";
import { detectGitChangedFiles } from "./git-changes.ts";

export interface VerifyOptions {
  changed?: boolean;
  changedFiles?: string[];
  targetFiles?: string[];
}

export async function verifyProject(
  rootDirInput = ".",
  options: VerifyOptions = {},
): Promise<VerifyReport> {
  const project = await loadMmxProject(rootDirInput, options.targetFiles);

  let changedFiles = options.changedFiles ?? [];
  if (options.changed && changedFiles.length === 0) {
    changedFiles = detectGitChangedFiles(project.rootDir);
  }

  return verifyLoadedProject(project, changedFiles);
}

// Public surface of the pure compiler core (docs/spec/06-self-hosting.md S0.1).
// Everything reachable from here is a function of text in, text out: no file system, processes,
// environment, clock, or randomness. Drivers (src/cli, src/ir/loader.ts, src/transpiler/index.ts)
// do the I/O around it.
export { type CompileOptions, type CompileResult, compileProject } from "./compile.ts";
export {
  type MmxLockfile,
  checkLockfile,
  computeLockfileFromTexts,
  parseLockfileText,
  serializeLockfile,
} from "./lockfile.ts";
export { normalizePosixPath } from "./paths.ts";
export {
  type LoadedMmxFile,
  type LoadedMmxProject,
  type MissingUseRef,
  loadProjectFromSource,
} from "./project.ts";
export type { ProjectSource } from "./source.ts";
export { verifyLoadedProject } from "./verify.ts";
export { MMX_VERSION } from "./version.ts";

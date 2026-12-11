/**
 * Everything the compiler core may read from a project (docs/spec/06-self-hosting.md S0.1, 4.2).
 * Paths are POSIX paths relative to the project root. The driver (src/ir/loader.ts) fills it from
 * disk; the core never opens a file itself, so any driver — including a self-hosted one — can feed it.
 */
export interface ProjectSource {
  /** Project root as given by the driver. A label only; the core never resolves or opens it. */
  readonly rootDir: string;
  /** IR files to compile (`.mmx.json`), as discovered by the driver. */
  readonly irPaths: readonly string[];
  /** File texts: every IR file, every `custom/*.ts` module, every `assets/**` file (M15), and `mmx.lock.json` when present. */
  readonly files: ReadonlyMap<string, string>;
  /** Paths known to exist: every key of `files` plus each existing `uses` target. */
  readonly existingPaths: ReadonlySet<string>;
}

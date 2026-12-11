import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { relative, resolve } from "node:path";
import { normalizePosixPath } from "../ir/loader.ts";
import { compareCodePoints } from "../ir/ordering.ts";
import { type MappedCompilerError, parseCompilerAndTestErrors } from "../transpiler/sourcemap.ts";

export interface TypecheckResult {
  ok: boolean;
  exitCode: 0 | 3;
  mappedErrors: MappedCompilerError[];
  rawOutput: string;
}

const TOOL_ROOT = import.meta.dir.includes("$bunfs")
  ? process.cwd()
  : resolve(import.meta.dir, "../..");

function collectTsFiles(dir: string, acc: string[]): void {
  if (!existsSync(dir)) {
    return;
  }
  const entries = readdirSync(dir, { withFileTypes: true }).sort((a, b) =>
    compareCodePoints(a.name, b.name),
  );
  for (const entry of entries) {
    const full = resolve(dir, entry.name);
    if (entry.isDirectory()) {
      collectTsFiles(full, acc);
    } else if (entry.isFile() && entry.name.endsWith(".ts")) {
      acc.push(full);
    }
  }
}

function scanCustomGuardrails(rootDir: string): MappedCompilerError[] {
  const customDir = resolve(rootDir, "custom");
  if (!existsSync(customDir)) {
    return [];
  }
  const files: string[] = [];
  collectTsFiles(customDir, files);
  const errors: MappedCompilerError[] = [];

  for (const filePath of files) {
    const rel = normalizePosixPath(relative(rootDir, filePath));
    const lines = readFileSync(filePath, "utf8").split(/\r?\n/);
    for (let i = 0; i < lines.length; i += 1) {
      const line = lines[i] ?? "";
      if (/@ts-ignore|@ts-expect-error/.test(line)) {
        errors.push({
          file: rel,
          node_id: "custom",
          source_file: rel,
          source_line: i + 1,
          compiler_error:
            "Forbidden @ts-ignore / @ts-expect-error directive in custom/ escape hatch.",
          fix_scope: rel,
        });
      }
      // Block `as Type` assertions (allow `as const` only if ever present, or block non-const `as`)
      if (/\bas\s+(?!const\b)[A-Za-z_{\[]/.test(line)) {
        errors.push({
          file: rel,
          node_id: "custom",
          source_file: rel,
          source_line: i + 1,
          compiler_error: "Forbidden 'as' type assertion in custom/ escape hatch.",
          fix_scope: rel,
        });
      }
    }
  }

  return errors;
}

export async function runTypecheckAndLint(rootDirInput: string): Promise<TypecheckResult> {
  const rootDir = resolve(process.cwd(), rootDirInput);
  const guardrailErrors = scanCustomGuardrails(rootDir);
  if (guardrailErrors.length > 0) {
    return {
      ok: false,
      exitCode: 3,
      mappedErrors: guardrailErrors,
      rawOutput: guardrailErrors
        .map((e) => `${e.source_file}:${e.source_line}: ${e.compiler_error}`)
        .join("\n"),
    };
  }

  // Create a temporary strict tsconfig inside rootDir/.mmx-check-tsconfig.json if rootDir lacks tsconfig.json
  const hasRootTsconfig = existsSync(resolve(rootDir, "tsconfig.json"));
  const tempTsconfigPath = resolve(rootDir, ".mmx-check-tsconfig.json");
  const nodeModulesDir = existsSync(resolve(rootDir, "node_modules"))
    ? resolve(rootDir, "node_modules")
    : resolve(TOOL_ROOT, "node_modules");

  const includePatterns = ["generated/**/*.ts"];
  if (existsSync(resolve(rootDir, "custom"))) {
    includePatterns.push("custom/**/*.ts");
  }

  if (!hasRootTsconfig) {
    const typeRoots = [resolve(nodeModulesDir, "@types")];
    const checkConfig = {
      compilerOptions: {
        target: "ESNext",
        module: "ESNext",
        moduleResolution: "bundler",
        moduleDetection: "force",
        allowImportingTsExtensions: true,
        verbatimModuleSyntax: true,
        noEmit: true,
        strict: true,
        noUncheckedIndexedAccess: true,
        exactOptionalPropertyTypes: true,
        noImplicitReturns: true,
        noFallthroughCasesInSwitch: true,
        skipLibCheck: true,
        typeRoots,
        types: ["bun"],
        baseUrl: ".",
        paths: {
          "*": [`${normalizePosixPath(nodeModulesDir)}/*`],
        },
      },
      include: includePatterns,
    };
    mkdirSync(rootDir, { recursive: true });
    writeFileSync(tempTsconfigPath, `${JSON.stringify(checkConfig, null, 2)}\n`, "utf8");
  }

  const tscBin = resolve(
    TOOL_ROOT,
    "node_modules/.bin",
    process.platform === "win32" ? "tsc.exe" : "tsc",
  );
  const tscCmd = existsSync(tscBin)
    ? [tscBin, "--noEmit", "-p", hasRootTsconfig ? "tsconfig.json" : ".mmx-check-tsconfig.json"]
    : [
        "bunx",
        "tsc",
        "--noEmit",
        "-p",
        hasRootTsconfig ? "tsconfig.json" : ".mmx-check-tsconfig.json",
      ];

  const tscProc = Bun.spawnSync(tscCmd, {
    cwd: rootDir,
    stdout: "pipe",
    stderr: "pipe",
  });

  if (!hasRootTsconfig && existsSync(tempTsconfigPath)) {
    rmSync(tempTsconfigPath, { force: true });
  }

  const tscOut = `${tscProc.stdout.toString()}\n${tscProc.stderr.toString()}`.trim();

  // Format and lint generated/ (and custom/ if present) with Biome using TOOL_ROOT biome.json
  const biomeBin = resolve(
    TOOL_ROOT,
    "node_modules/.bin",
    process.platform === "win32" ? "biome.exe" : "biome",
  );
  const checkTargets = ["generated"];
  if (existsSync(resolve(rootDir, "custom"))) {
    checkTargets.push("custom");
  }

  // Format generated/ first for deterministic canonical formatting
  const formatCmd = existsSync(biomeBin)
    ? [biomeBin, "check", "--write", "--config-path", TOOL_ROOT, ...checkTargets]
    : ["bunx", "biome", "check", "--write", "--config-path", TOOL_ROOT, ...checkTargets];

  Bun.spawnSync(formatCmd, {
    cwd: rootDir,
    stdout: "pipe",
    stderr: "pipe",
  });

  const lintCmd = existsSync(biomeBin)
    ? [biomeBin, "check", "--config-path", TOOL_ROOT, ...checkTargets]
    : ["bunx", "biome", "check", "--config-path", TOOL_ROOT, ...checkTargets];

  const biomeProc = Bun.spawnSync(lintCmd, {
    cwd: rootDir,
    stdout: "pipe",
    stderr: "pipe",
  });

  const biomeOut = `${biomeProc.stdout.toString()}\n${biomeProc.stderr.toString()}`.trim();
  const combinedOut = [tscOut, biomeOut].filter((s) => s.length > 0).join("\n");

  if (tscProc.exitCode !== 0 || biomeProc.exitCode !== 0) {
    const mappedErrors = parseCompilerAndTestErrors(combinedOut, rootDir);
    return {
      ok: false,
      exitCode: 3,
      mappedErrors,
      rawOutput: combinedOut,
    };
  }

  return {
    ok: true,
    exitCode: 0,
    mappedErrors: [],
    rawOutput: combinedOut,
  };
}

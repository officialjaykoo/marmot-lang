import { existsSync, mkdirSync, writeFileSync } from "node:fs";
import { basename, resolve } from "node:path";
import { computeLockfileData, writeLockfile } from "../../transpiler/lockfile.ts";

export interface InitCommandOptions {
  name?: string;
}

export async function runInitCommand(
  targetDirInput = ".",
  options: InitCommandOptions = {},
): Promise<number> {
  const targetDir = resolve(process.cwd(), targetDirInput);
  const projectName = options.name ?? basename(targetDir);

  mkdirSync(resolve(targetDir, "ir/models"), { recursive: true });
  mkdirSync(resolve(targetDir, "ir/endpoints"), { recursive: true });
  mkdirSync(resolve(targetDir, "ir/jobs"), { recursive: true });
  mkdirSync(resolve(targetDir, "custom"), { recursive: true });
  mkdirSync(resolve(targetDir, "generated"), { recursive: true });

  const configPath = resolve(targetDir, "marmot.config.json");
  if (!existsSync(configPath)) {
    writeFileSync(
      configPath,
      `${JSON.stringify(
        {
          name: projectName,
          schema_version: "0.1",
          target: {
            runtime: "bun",
            http: "hono",
            orm: "drizzle",
            validation: "zod",
            linter: "biome",
          },
          paths: {
            ir: "ir",
            generated: "generated",
            custom: "custom",
          },
        },
        null,
        2,
      )}\n`,
      "utf8",
    );
  }

  const pkgPath = resolve(targetDir, "package.json");
  if (!existsSync(pkgPath)) {
    writeFileSync(
      pkgPath,
      `${JSON.stringify(
        {
          name: projectName,
          version: "0.1.0",
          license: "MIT",
          type: "module",
          scripts: {
            typecheck: "bunx tsc --noEmit",
            lint: "bunx biome check .",
            test: "bun test",
          },
          dependencies: {
            "decimal.js": "^10.6.0",
            "drizzle-orm": "^0.41.0",
            hono: "^4.13.23",
            zod: "^3.25.76",
          },
          devDependencies: {
            "@biomejs/biome": "^1.9.4",
            "@types/bun": "^1.4.5",
            typescript: "^5.9.3",
          },
        },
        null,
        2,
      )}\n`,
      "utf8",
    );
  }

  const gitignorePath = resolve(targetDir, ".gitignore");
  if (!existsSync(gitignorePath)) {
    writeFileSync(
      gitignorePath,
      `${["node_modules/", "dist/", "*.db", "*.sqlite", ".env", ".env.*"].join("\n")}\n`,
      "utf8",
    );
  }

  const tsconfigPath = resolve(targetDir, "tsconfig.json");
  if (!existsSync(tsconfigPath)) {
    writeFileSync(
      tsconfigPath,
      `${JSON.stringify(
        {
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
            types: ["bun"],
          },
          include: ["generated/**/*.ts", "custom/**/*.ts"],
        },
        null,
        2,
      )}\n`,
      "utf8",
    );
  }

  const biomePath = resolve(targetDir, "biome.json");
  if (!existsSync(biomePath)) {
    writeFileSync(
      biomePath,
      `${JSON.stringify(
        {
          $schema: "https://biomejs.dev/schemas/1.9.4/schema.json",
          organizeImports: { enabled: true },
          formatter: { enabled: true, indentStyle: "space", indentWidth: 2, lineWidth: 100 },
          linter: {
            enabled: true,
            rules: {
              recommended: true,
              suspicious: { noExplicitAny: "error" },
            },
          },
          overrides: [
            {
              include: ["custom/**/*.ts"],
              linter: {
                rules: {
                  suspicious: { noExplicitAny: "error" },
                  style: {
                    noRestrictedGlobals: {
                      level: "error",
                      options: { deniedGlobals: ["fetch", "process", "Bun"] },
                    },
                  },
                  nursery: {
                    noProcessEnv: "error",
                    noRestrictedImports: {
                      level: "error",
                      options: {
                        paths: {
                          fs: "Escape hatch custom/ modules cannot perform filesystem I/O.",
                          "node:fs": "Escape hatch custom/ modules cannot perform filesystem I/O.",
                          "node:http": "Escape hatch custom/ modules cannot perform network I/O.",
                          "node:net": "Escape hatch custom/ modules cannot perform network I/O.",
                          "drizzle-orm": "Escape hatch custom/ modules cannot access the database.",
                        },
                      },
                    },
                  },
                },
              },
            },
          ],
        },
        null,
        2,
      )}\n`,
      "utf8",
    );
  }

  const sampleCustomPath = resolve(targetDir, "custom/sample.ts");
  if (!existsSync(sampleCustomPath)) {
    writeFileSync(
      sampleCustomPath,
      [
        'import Decimal from "decimal.js";',
        "",
        "// Pure Escape Hatch sample (no I/O, no any, no type assertions).",
        "export function addFixedFee(args: { amount: string; fee: string }): string {",
        "  return new Decimal(args.amount).plus(new Decimal(args.fee)).toFixed(2);",
        "}",
        "",
      ].join("\n"),
      "utf8",
    );
  }

  const lockData = computeLockfileData(targetDir, []);
  writeLockfile(targetDir, lockData);

  console.log(`mmx init: initialized project '${projectName}' at ${targetDir.replace(/\\/g, "/")}`);
  return 0;
}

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
  mkdirSync(resolve(targetDir, "ir/fns"), { recursive: true });
  mkdirSync(resolve(targetDir, "ir/commands"), { recursive: true });
  mkdirSync(resolve(targetDir, "ir/types"), { recursive: true });
  mkdirSync(resolve(targetDir, "custom"), { recursive: true });
  mkdirSync(resolve(targetDir, "generated"), { recursive: true });
  mkdirSync(resolve(targetDir, ".agents/skills/marmot-author"), { recursive: true });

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

  const agentsMdPath = resolve(targetDir, "AGENTS.md");
  if (!existsSync(agentsMdPath)) {
    writeFileSync(
      agentsMdPath,
      [
        `# ${projectName} — MarmotLang (mmx) Agent Guidelines`,
        "",
        "This project uses **MarmotLang (`mmx`)** (`MMX-IR` -> **Bun + Hono + Drizzle ORM + Zod + Biome**).",
        "",
        "Before authoring IR, read the authoring guide at `.agents/skills/marmot-author/SKILL.md` (plain Markdown; no agent-specific skill loader required).",
        "",
        "## Standard Authoring Loop (Zero-API / Offline CLI)",
        "1. Run `mmx prompt --scope <target.mmx.json> --with-examples` before modifying IR.",
        "2. Edit declarative files in `ir/` or pure Escape Hatch helpers in `custom/` (never edit `generated/` directly).",
        "3. Run `mmx verify --format json` (exits 0 on clean semantic checks `MMX-E001`–`MMX-E015`).",
        "4. Run `mmx build` (transpiles `generated/`, generates `generated/openapi.json`, runs `tsc` + `biome`).",
        "5. Run `mmx test` to verify contract test cases (or `mmx dev` to serve locally).",
        "",
        "## Hard Rules",
        '- Never hardcode secrets or tokens; declare them in model `env[]` and reference `{ "$env": "VAR" }` or `` "`Bearer ${env.VAR}`" ``.',
        "- Never convert `decimal` fields to JS `number` floats; use `dec.add/sub/mul/div/gte/gt/lte/lt/eq` or `decimal.js`.",
        "- Inside `custom/`, write pure synchronous/deterministic TypeScript without `fetch`, `process`, `Bun`, `fs`, `drizzle-orm`, `any`, or `as` assertions.",
        "",
      ].join("\n"),
      "utf8",
    );
  }

  const skillPath = resolve(targetDir, ".agents/skills/marmot-author/SKILL.md");
  if (!existsSync(skillPath)) {
    writeFileSync(
      skillPath,
      [
        "---",
        "name: marmot-author",
        "description: Author valid MMX-IR v0.1 models, endpoints, jobs, fns, commands, and pure custom/ helpers cleanly on the first attempt.",
        "---",
        "",
        "# MarmotLang Authoring Guide",
        "",
        '- Use `schema_version: "0.1"` and snake_case IDs (`^[a-z][a-z0-9_]{1,48}$`).',
        '- Document kinds: `model` (ir/models), `endpoint` (ir/endpoints, HTTP API), `job` (ir/jobs, batch), `fn` (ir/fns, reusable typed function), `command` (ir/commands, CLI program run by `mmx exec`, packaged by `mmx compile --target cli`), `type` (ir/types, a named record `fields` or a tagged sum type `tag` + `variants`; use it as `{ "type": "ref", "name": "<id>" }`, no cycles).',
        "- Data & control step ops: `guard`, `db_get`, `db_query`, `db_insert`, `db_update`, `db_delete`, `http_call`, `custom_call`, `call` (invoke an `fn`), `transaction`, `parallel`, `return`.",
        "- Value step ops (flat, no nested loops): `let` (add `type` to validate e.g. `json.parse` output), `map` (filter + transform an array), `reduce` (fold an array; `returns` required; `stop_when` ends early), `select` (first true case of `cases`, else `default`). A `map`/`reduce` body is either one `expr` or a separate `fn` (`fn` + `args`) for multi-step bodies.",
        '- File step ops (need a model capability `{ "type": "fs", "url": { "$env": "WORKSPACE_DIR" } }`): `fs_read`, `fs_write`, `fs_list`, `fs_exists` (boolean), `fs_delete` (`recursive` for folders; a missing path gives `deleted: false` unless `not_found_error` is set) (paths stay inside the root; no `..` or absolute paths). A `command` can take the root from a flag with `fs_roots`: `{ "<fs capability id>": "<flag name>" }`.',
        '- Standard library inside expressions: `str.*`, `arr.*`, `json.*`, `math.*`, `dec.*`, `bint.*`, `sec.*`, `ver.*`, `time.*`, `path.*` (`join`, `dirname`, `basename`, `relative`, `normalize`; strings only, always `/`), `asset.text("<name>")` (one string literal naming a file under `assets/`), `re.*` (`test`, `matchAll`), `map.*` (string-keyed dictionaries, type `{ "type": "map", "values": ... }`), `set.*` (sorted unique string arrays). Sorts use code point order. Unvalidated JSON is `{ "type": "json_any" }`: inspect it with `json.tryParse`, `json.kind`, `json.get(v, [path])`, `json.has`, `json.flatten` (a node table, no recursion).',
        "- Namespaces: a `fn` or `type` in a subfolder (`ir/fns/text/norm.mmx.json`, id `norm`) is named `text/norm`; `call.fn`, `map.fn`, `reduce.fn` and `ref` always use the full qualified name. `export: false` keeps a `fn` or `type` visible only to its own folder.",
        "- Never nest `transaction` or `parallel` inside one another (`MMX-E008`), and never put `http_call` inside `transaction` (`MMX-E009`).",
        "- Every `endpoint`, `fn`, and `command` must terminate with a `return` step (`MMX-E015`); a failing `command` exits `1` (declared domain error) or `2` (bad args, `INVALID_ARGUMENTS`), so contract tests can assert `expect.error_code`; `fn` calls must not form cycles (`MMX-E013`); `for_update` locks belong inside `transaction` (`MMX-E010`).",
        "- For `decimal` fields, always use `dec.add(a, b)`, `dec.sub(a, b)`, `dec.gte(a, b)`, `dec.gt(a, b)` (`MMX-E011`).",
        "- Always finish edits by running `mmx verify`, `mmx build`, and `mmx test`.",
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

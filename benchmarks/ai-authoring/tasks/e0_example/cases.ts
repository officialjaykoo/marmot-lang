import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import {
  assertEqual,
  assertTrue,
  expectCliError,
  expectErr,
  expectOk,
  parseJsonLine,
} from "../../harness/assert.ts";
import type { TaskCases, TaskInstance } from "../../harness/types.ts";

function writeWorkspaceFile(t: TaskInstance, rel: string, content: string): void {
  const full = join(t.workspaceDir, rel);
  mkdirSync(dirname(full), { recursive: true });
  writeFileSync(full, content, "utf8");
}

function jsonRequest(body: unknown): RequestInit {
  return {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(body),
  };
}

async function readBody(res: Response): Promise<unknown> {
  return res.json();
}

const tasks: TaskCases = {
  taskId: "e0_example",
  cases: [
    {
      name: "normalize_tags trims, lowercases, de-duplicates and sorts",
      async run(t) {
        const out = expectOk(
          await t.callFn("normalize_tags", {
            tags: [" Zeta", "alpha", "ALPHA ", "", "  ", "Beta"],
          }),
        );
        assertEqual(out, { tags: ["alpha", "beta", "zeta"], count: 3 }, "result");
      },
    },
    {
      name: "normalize_tags accepts exactly 5 distinct tags",
      async run(t) {
        const out = expectOk(
          await t.callFn("normalize_tags", { tags: ["e", "d", "c", "b", "a", "A", "e"] }),
        );
        assertEqual(out, { tags: ["a", "b", "c", "d", "e"], count: 5 }, "result");
      },
    },
    {
      name: "normalize_tags rejects more than 5 tags with TOO_MANY_TAGS",
      async run(t) {
        expectErr(
          await t.callFn("normalize_tags", { tags: ["a", "b", "c", "d", "e", "f"] }),
          "TOO_MANY_TAGS",
        );
      },
    },
    {
      name: "count_lines counts lines and writes counts.json",
      async run(t) {
        writeWorkspaceFile(t, "notes.txt", "one\n\n  \ntwo\nthree\n");
        const res = await t.runCommand("count_lines", { path: "notes.txt" }, {});
        assertEqual(res.exitCode, 0, "exit code");
        assertEqual(parseJsonLine(res.stdout), { output_path: "counts.json", lines: 5 }, "stdout");
        const written = JSON.parse(readFileSync(join(t.workspaceDir, "counts.json"), "utf8"));
        assertEqual(written, { lines: 5, non_empty: 3 }, "counts.json");
      },
    },
    {
      name: "count_lines handles an empty file, a missing final newline and --out",
      async run(t) {
        writeWorkspaceFile(t, "empty.txt", "");
        writeWorkspaceFile(t, "tail.txt", "a\nb");
        const empty = await t.runCommand(
          "count_lines",
          { path: "empty.txt" },
          { out: "out/e.json" },
        );
        assertEqual(
          parseJsonLine(empty.stdout),
          { output_path: "out/e.json", lines: 0 },
          "empty stdout",
        );
        assertEqual(
          JSON.parse(readFileSync(join(t.workspaceDir, "out/e.json"), "utf8")),
          { lines: 0, non_empty: 0 },
          "empty file",
        );
        const tail = await t.runCommand("count_lines", { path: "tail.txt" }, {});
        assertEqual(
          parseJsonLine(tail.stdout),
          { output_path: "counts.json", lines: 2 },
          "tail stdout",
        );
      },
    },
    {
      name: "count_lines on a missing file exits 1 with FILE_NOT_FOUND",
      async run(t) {
        expectCliError(
          await t.runCommand("count_lines", { path: "nope.txt" }, {}),
          1,
          "FILE_NOT_FOUND",
        );
      },
    },
    {
      name: "count_lines rejects paths outside the workspace",
      async run(t) {
        expectCliError(
          await t.runCommand("count_lines", { path: "../secret.txt" }, {}),
          1,
          "PATH_OUTSIDE_WORKSPACE",
        );
        expectCliError(
          await t.runCommand("count_lines", { path: "/etc/passwd" }, {}),
          1,
          "PATH_OUTSIDE_WORKSPACE",
        );
      },
    },
    {
      name: "count_lines without the path argument exits 2 with INVALID_ARGUMENTS",
      async run(t) {
        expectCliError(await t.runCommand("count_lines", {}, {}), 2, "INVALID_ARGUMENTS");
      },
    },
    {
      name: "POST /v1/bookmarks creates a bookmark with a generated id",
      async run(t) {
        const res = await t.request(
          "/v1/bookmarks",
          jsonRequest({ url: "https://a.example", title: "A" }),
        );
        assertEqual(res.status, 201, "status");
        const body = (await readBody(res)) as { id?: unknown; url?: unknown; title?: unknown };
        assertTrue(typeof body.id === "string" && body.id.length >= 8, "id is a string");
        assertEqual([body.url, body.title], ["https://a.example", "A"], "url and title");
      },
    },
    {
      name: "GET /v1/bookmarks/:id returns the stored bookmark",
      async run(t) {
        const created = (await readBody(
          await t.request("/v1/bookmarks", jsonRequest({ url: "https://b.example", title: "B" })),
        )) as { id: string };
        const res = await t.request(`/v1/bookmarks/${created.id}`);
        assertEqual(res.status, 200, "status");
        assertEqual(
          await readBody(res),
          { id: created.id, url: "https://b.example", title: "B" },
          "body",
        );
      },
    },
    {
      name: "GET /v1/bookmarks/:id for an unknown id returns 404 BOOKMARK_NOT_FOUND",
      async run(t) {
        const res = await t.request("/v1/bookmarks/11111111-1111-4111-8111-111111111111");
        assertEqual(res.status, 404, "status");
        const body = (await readBody(res)) as { error?: { code?: unknown } };
        assertEqual(body.error?.code, "BOOKMARK_NOT_FOUND", "error code");
      },
    },
    {
      name: "GET /v1/bookmarks lists items sorted by title",
      async run(t) {
        for (const title of ["Pear", "Apple", "Mango"]) {
          await t.request("/v1/bookmarks", jsonRequest({ url: `https://${title}.example`, title }));
        }
        const res = await t.request("/v1/bookmarks");
        assertEqual(res.status, 200, "status");
        const body = (await readBody(res)) as { items?: { title: string }[] };
        assertEqual(
          (body.items ?? []).map((i) => i.title),
          ["Apple", "Mango", "Pear"],
          "titles",
        );
      },
    },
    {
      name: "POST /v1/bookmarks with a bad body returns 400 VALIDATION_ERROR",
      async run(t) {
        const bodies = [
          { url: "", title: "x" },
          { url: "https://a.example", title: "t".repeat(81) },
          { url: "https://a.example" },
        ];
        for (const bad of bodies) {
          const res = await t.request("/v1/bookmarks", jsonRequest(bad));
          assertEqual(res.status, 400, "status");
          const body = (await readBody(res)) as { error?: { code?: unknown } };
          assertEqual(body.error?.code, "VALIDATION_ERROR", "error code");
        }
      },
    },
  ],
};

export default tasks;

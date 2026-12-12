import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { assertEqual, expectCliError, parseJsonLine } from "../../harness/assert.ts";
import type { TaskCases, TaskInstance } from "../../harness/types.ts";

function writeWorkspaceFile(t: TaskInstance, rel: string, content: string): void {
  const full = join(t.workspaceDir, rel);
  mkdirSync(dirname(full), { recursive: true });
  writeFileSync(full, content, "utf8");
}

function readWorkspaceFile(t: TaskInstance, rel: string): string {
  return readFileSync(join(t.workspaceDir, rel), "utf8");
}

const tasks: TaskCases = {
  taskId: "t6_docs_index",
  cases: [
    {
      name: "writes INDEX.md with the exact text for a flat folder",
      async run(t) {
        writeWorkspaceFile(t, "docs/b.md", "# Beta guide\n\ntext\n");
        writeWorkspaceFile(t, "docs/a.md", "# Alpha\n");
        const res = await t.runCommand("docs_index", { dir: "docs" }, {});
        assertEqual(res.exitCode, 0, "exit code");
        assertEqual(
          parseJsonLine(res.stdout),
          { count: 2, output_path: "docs/INDEX.md" },
          "stdout",
        );
        assertEqual(
          readWorkspaceFile(t, "docs/INDEX.md"),
          "# Index\n\n- [Alpha](a.md)\n- [Beta guide](b.md)\n",
          "INDEX.md",
        );
      },
    },
    {
      name: "indexes nested folders with / separated relative paths",
      async run(t) {
        writeWorkspaceFile(t, "docs/top.md", "# Top\n");
        writeWorkspaceFile(t, "docs/guide/intro.md", "# Intro\n");
        writeWorkspaceFile(t, "docs/guide/deep/more.md", "# More\n");
        const res = await t.runCommand("docs_index", { dir: "docs" }, {});
        assertEqual(
          parseJsonLine(res.stdout),
          { count: 3, output_path: "docs/INDEX.md" },
          "stdout",
        );
        assertEqual(
          readWorkspaceFile(t, "docs/INDEX.md"),
          "# Index\n\n- [More](guide/deep/more.md)\n- [Intro](guide/intro.md)\n- [Top](top.md)\n",
          "INDEX.md",
        );
      },
    },
    {
      name: "a file without a heading is titled by its name without .md",
      async run(t) {
        writeWorkspaceFile(t, "docs/notes.md", "just text\nno heading here\n");
        writeWorkspaceFile(t, "docs/sub/plain.v2.md", "");
        await t.runCommand("docs_index", { dir: "docs" }, {});
        assertEqual(
          readWorkspaceFile(t, "docs/INDEX.md"),
          "# Index\n\n- [notes](notes.md)\n- [plain.v2](sub/plain.v2.md)\n",
          "INDEX.md",
        );
      },
    },
    {
      name: "uses the first line starting with '# ' even when it is not the first line",
      async run(t) {
        writeWorkspaceFile(
          t,
          "docs/late.md",
          "intro text\n## Not a title\n#NoSpace\n#  Real title  \n# Second heading\n",
        );
        await t.runCommand("docs_index", { dir: "docs" }, {});
        assertEqual(
          readWorkspaceFile(t, "docs/INDEX.md"),
          "# Index\n\n- [Real title](late.md)\n",
          "INDEX.md",
        );
      },
    },
    {
      name: "ignores files that do not end in .md",
      async run(t) {
        writeWorkspaceFile(t, "docs/a.md", "# A\n");
        writeWorkspaceFile(t, "docs/b.txt", "# B\n");
        writeWorkspaceFile(t, "docs/c.md.bak", "# C\n");
        writeWorkspaceFile(t, "docs/d.MD", "# D\n");
        writeWorkspaceFile(t, "docs/sub/e.json", "{}");
        const res = await t.runCommand("docs_index", { dir: "docs" }, {});
        assertEqual(
          parseJsonLine(res.stdout),
          { count: 1, output_path: "docs/INDEX.md" },
          "stdout",
        );
        assertEqual(readWorkspaceFile(t, "docs/INDEX.md"), "# Index\n\n- [A](a.md)\n", "INDEX.md");
      },
    },
    {
      name: "sorts by relative path in code point order",
      async run(t) {
        writeWorkspaceFile(t, "docs/a/b.md", "# In folder\n");
        writeWorkspaceFile(t, "docs/a.md", "# Plain\n");
        writeWorkspaceFile(t, "docs/B.md", "# Capital\n");
        writeWorkspaceFile(t, "docs/_x.md", "# Underscore\n");
        await t.runCommand("docs_index", { dir: "docs" }, {});
        assertEqual(
          readWorkspaceFile(t, "docs/INDEX.md"),
          "# Index\n\n- [Capital](B.md)\n- [Underscore](_x.md)\n- [Plain](a.md)\n- [In folder](a/b.md)\n",
          "INDEX.md",
        );
      },
    },
    {
      name: "an empty folder gets an INDEX.md with only the header",
      async run(t) {
        mkdirSync(join(t.workspaceDir, "empty"), { recursive: true });
        const res = await t.runCommand("docs_index", { dir: "empty" }, {});
        assertEqual(res.exitCode, 0, "exit code");
        assertEqual(
          parseJsonLine(res.stdout),
          { count: 0, output_path: "empty/INDEX.md" },
          "stdout",
        );
        assertEqual(readWorkspaceFile(t, "empty/INDEX.md"), "# Index\n\n", "INDEX.md");
      },
    },
    {
      name: "running twice gives the same INDEX.md and never indexes the old one",
      async run(t) {
        writeWorkspaceFile(t, "docs/a.md", "# A\n");
        writeWorkspaceFile(t, "docs/sub/INDEX.md", "# Sub index\n");
        const first = await t.runCommand("docs_index", { dir: "docs" }, {});
        const text = readWorkspaceFile(t, "docs/INDEX.md");
        const second = await t.runCommand("docs_index", { dir: "docs" }, {});
        assertEqual(parseJsonLine(first.stdout), parseJsonLine(second.stdout), "stdout");
        assertEqual(readWorkspaceFile(t, "docs/INDEX.md"), text, "INDEX.md after rerun");
        assertEqual(text, "# Index\n\n- [A](a.md)\n- [Sub index](sub/INDEX.md)\n", "INDEX.md text");
      },
    },
    {
      name: "works for a folder that is itself nested",
      async run(t) {
        writeWorkspaceFile(t, "site/docs/a.md", "# A\n");
        const res = await t.runCommand("docs_index", { dir: "site/docs" }, {});
        assertEqual(
          parseJsonLine(res.stdout),
          { count: 1, output_path: "site/docs/INDEX.md" },
          "stdout",
        );
        assertEqual(
          readWorkspaceFile(t, "site/docs/INDEX.md"),
          "# Index\n\n- [A](a.md)\n",
          "INDEX.md",
        );
      },
    },
    {
      name: "a missing folder exits 1 with DIR_NOT_FOUND",
      async run(t) {
        expectCliError(await t.runCommand("docs_index", { dir: "nope" }, {}), 1, "DIR_NOT_FOUND");
      },
    },
    {
      name: "paths outside the workspace exit 1 with PATH_OUTSIDE_WORKSPACE",
      async run(t) {
        expectCliError(
          await t.runCommand("docs_index", { dir: "../docs" }, {}),
          1,
          "PATH_OUTSIDE_WORKSPACE",
        );
        expectCliError(
          await t.runCommand("docs_index", { dir: "/tmp" }, {}),
          1,
          "PATH_OUTSIDE_WORKSPACE",
        );
      },
    },
    {
      name: "a missing dir argument exits 2 with INVALID_ARGUMENTS",
      async run(t) {
        expectCliError(await t.runCommand("docs_index", {}, {}), 2, "INVALID_ARGUMENTS");
      },
    },
  ],
};

export default tasks;

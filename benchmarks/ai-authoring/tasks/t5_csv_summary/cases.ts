import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import {
  assertDecimalEqual,
  assertEqual,
  expectCliError,
  parseJsonLine,
} from "../../harness/assert.ts";
import type { TaskCases, TaskInstance } from "../../harness/types.ts";

function writeWorkspaceFile(t: TaskInstance, rel: string, content: string): void {
  const full = join(t.workspaceDir, rel);
  mkdirSync(dirname(full), { recursive: true });
  writeFileSync(full, content, "utf8");
}

interface Summary {
  rows?: unknown;
  categories?: { category?: unknown; count?: unknown; total?: unknown }[];
}

function readSummary(t: TaskInstance, rel: string): Summary {
  return JSON.parse(readFileSync(join(t.workspaceDir, rel), "utf8")) as Summary;
}

function checkCategories(
  summary: Summary,
  expected: readonly { category: string; count: number; total: string }[],
): void {
  const got = summary.categories ?? [];
  assertEqual(
    got.map((c) => [c.category, c.count]),
    expected.map((c) => [c.category, c.count]),
    "categories and counts",
  );
  expected.forEach((c, i) => {
    assertDecimalEqual(got[i]?.total, c.total, `total of ${c.category}`);
  });
}

const tasks: TaskCases = {
  taskId: "t5_csv_summary",
  cases: [
    {
      name: "sums amounts per category exactly and writes summary.json",
      async run(t) {
        writeWorkspaceFile(
          t,
          "sales.csv",
          "category,amount\nfood,0.10\nfood,0.20\ntools,12\nfood,3.5\ntools,0.05\n",
        );
        const res = await t.runCommand("csv_summary", { input_path: "sales.csv" }, {});
        assertEqual(res.exitCode, 0, "exit code");
        assertEqual(parseJsonLine(res.stdout), { output_path: "summary.json", rows: 5 }, "stdout");
        const summary = readSummary(t, "summary.json");
        assertEqual(summary.rows, 5, "rows");
        checkCategories(summary, [
          { category: "food", count: 3, total: "3.80" },
          { category: "tools", count: 2, total: "12.05" },
        ]);
      },
    },
    {
      name: "does not lose precision on many small decimals",
      async run(t) {
        const lines = Array.from({ length: 10 }, () => "x,0.1").join("\n");
        writeWorkspaceFile(t, "many.csv", `category,amount\n${lines}\n`);
        await t.runCommand("csv_summary", { input_path: "many.csv" }, {});
        checkCategories(readSummary(t, "summary.json"), [
          { category: "x", count: 10, total: "1.00" },
        ]);
      },
    },
    {
      name: "handles negative amounts",
      async run(t) {
        writeWorkspaceFile(t, "neg.csv", "category,amount\nrefund,-5.25\nrefund,2\nsale,-0.10\n");
        const res = await t.runCommand("csv_summary", { input_path: "neg.csv" }, {});
        assertEqual(res.exitCode, 0, "exit code");
        checkCategories(readSummary(t, "summary.json"), [
          { category: "refund", count: 2, total: "-3.25" },
          { category: "sale", count: 1, total: "-0.10" },
        ]);
      },
    },
    {
      name: "sorts categories by code point and trims category and amount",
      async run(t) {
        writeWorkspaceFile(t, "sort.csv", "category,amount\n b ,1\nB,2\na, 3 \n_z,4\nb,5\n");
        await t.runCommand("csv_summary", { input_path: "sort.csv" }, {});
        checkCategories(readSummary(t, "summary.json"), [
          { category: "B", count: 1, total: "2" },
          { category: "_z", count: 1, total: "4" },
          { category: "a", count: 1, total: "3" },
          { category: "b", count: 2, total: "6" },
        ]);
      },
    },
    {
      name: "--out writes to the given path and reports it",
      async run(t) {
        writeWorkspaceFile(t, "in.csv", "category,amount\na,1.5\n");
        const res = await t.runCommand(
          "csv_summary",
          { input_path: "in.csv" },
          { out: "out/s.json" },
        );
        assertEqual(res.exitCode, 0, "exit code");
        assertEqual(parseJsonLine(res.stdout), { output_path: "out/s.json", rows: 1 }, "stdout");
        checkCategories(readSummary(t, "out/s.json"), [{ category: "a", count: 1, total: "1.5" }]);
      },
    },
    {
      name: "accepts CRLF line endings and ignores blank lines",
      async run(t) {
        writeWorkspaceFile(
          t,
          "crlf.csv",
          "\r\ncategory,amount\r\n\r\na,1.25\r\n  \r\na,2\r\nb,3\r\n\r\n",
        );
        const res = await t.runCommand("csv_summary", { input_path: "crlf.csv" }, {});
        assertEqual(res.exitCode, 0, "exit code");
        assertEqual(parseJsonLine(res.stdout), { output_path: "summary.json", rows: 3 }, "stdout");
        checkCategories(readSummary(t, "summary.json"), [
          { category: "a", count: 2, total: "3.25" },
          { category: "b", count: 1, total: "3" },
        ]);
      },
    },
    {
      name: "a header-only file gives 0 rows and no categories",
      async run(t) {
        writeWorkspaceFile(t, "head.csv", "category,amount\n");
        const res = await t.runCommand("csv_summary", { input_path: "head.csv" }, {});
        assertEqual(res.exitCode, 0, "exit code");
        assertEqual(parseJsonLine(res.stdout), { output_path: "summary.json", rows: 0 }, "stdout");
        assertEqual(readSummary(t, "summary.json"), { rows: 0, categories: [] }, "summary.json");
      },
    },
    {
      name: "a wrong or missing header exits 1 with INVALID_HEADER",
      async run(t) {
        writeWorkspaceFile(t, "h1.csv", "name,amount\na,1\n");
        writeWorkspaceFile(t, "h2.csv", "category,amount,extra\na,1,2\n");
        writeWorkspaceFile(t, "h3.csv", "a,1\n");
        writeWorkspaceFile(t, "h4.csv", "\n  \n");
        for (const f of ["h1.csv", "h2.csv", "h3.csv", "h4.csv"]) {
          expectCliError(
            await t.runCommand("csv_summary", { input_path: f }, {}),
            1,
            "INVALID_HEADER",
          );
        }
      },
    },
    {
      name: "malformed rows exit 1 with INVALID_ROW",
      async run(t) {
        const bad = [
          "a",
          "a,1,2",
          ",5",
          "  ,5",
          "a,abc",
          "a,",
          "a,1.234",
          "a,.5",
          "a,1.",
          "a,+1",
          "a,1e3",
        ];
        for (const [i, row] of bad.entries()) {
          writeWorkspaceFile(t, `bad${i}.csv`, `category,amount\nok,1\n${row}\n`);
          expectCliError(
            await t.runCommand("csv_summary", { input_path: `bad${i}.csv` }, {}),
            1,
            "INVALID_ROW",
          );
        }
      },
    },
    {
      name: "a missing file exits 1 with FILE_NOT_FOUND",
      async run(t) {
        expectCliError(
          await t.runCommand("csv_summary", { input_path: "nope.csv" }, {}),
          1,
          "FILE_NOT_FOUND",
        );
      },
    },
    {
      name: "paths outside the workspace exit 1 with PATH_OUTSIDE_WORKSPACE",
      async run(t) {
        expectCliError(
          await t.runCommand("csv_summary", { input_path: "../x.csv" }, {}),
          1,
          "PATH_OUTSIDE_WORKSPACE",
        );
        expectCliError(
          await t.runCommand("csv_summary", { input_path: "/etc/x.csv" }, {}),
          1,
          "PATH_OUTSIDE_WORKSPACE",
        );
      },
    },
    {
      name: "a missing input_path exits 2 with INVALID_ARGUMENTS",
      async run(t) {
        expectCliError(await t.runCommand("csv_summary", {}, {}), 2, "INVALID_ARGUMENTS");
      },
    },
  ],
};

export default tasks;

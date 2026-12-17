// marmot: TS syntax, no async/Promise/npm
// Tests are literal input and expected output: no computing the expected value with the code under test.
import { summarize, isOutside } from "./main.marmot.ts";

function testSummarize(): Check[] {
  const r = summarize("\r\ncategory,amount\r\nfood, 1.50\r\n\r\nrent,100\nfood,2.25\n\n");
  return [
    assertEqual(r.kind, "ok"),
    assertEqual(r.kind === "ok" ? r.value.rows : -1, 3),
    assertEqual(r.kind === "ok" ? r.value.categories.length : -1, 2),
    assertEqual(r.kind === "ok" ? r.value.categories[0].category : "", "food"),
    assertEqual(r.kind === "ok" ? r.value.categories[0].count : -1, 2),
    assertEqual(r.kind === "ok" ? r.value.categories[0].total : "", "3.75"),
    assertEqual(r.kind === "ok" ? r.value.categories[1].total : "", "100"),
  ];
}

function testHeaderOnly(): Check[] {
  const r = summarize("category,amount\n");
  return [assertEqual(r.kind === "ok" ? r.value.rows : -1, 0), assertEqual(r.kind === "ok" ? r.value.categories.length : -1, 0)];
}

function testErrors(): Check[] {
  const a = summarize("");
  const b = summarize("Category,amount\nx,1");
  const c = summarize("category,amount\nx,1.234");
  const d = summarize("category,amount\n ,1");
  const e = summarize("category,amount\nx,1,2");
  return [
    assertEqual(a.kind === "err" ? a.error : "", "INVALID_HEADER"),
    assertEqual(b.kind === "err" ? b.error : "", "INVALID_HEADER"),
    assertEqual(c.kind === "err" ? c.error : "", "INVALID_ROW"),
    assertEqual(d.kind === "err" ? d.error : "", "INVALID_ROW"),
    assertEqual(e.kind === "err" ? e.error : "", "INVALID_ROW"),
  ];
}

function testPaths(): Check[] {
  return [assertEqual(isOutside("/etc/x"), true), assertEqual(isOutside("../x"), true), assertEqual(isOutside("data.csv"), false)];
}

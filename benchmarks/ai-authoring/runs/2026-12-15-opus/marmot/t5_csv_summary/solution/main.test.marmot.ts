// marmot: TS syntax, no async/Promise/npm
// Tests are literal input and expected output: no computing the expected value with the code under test.
import { summarize, renderSummary, isOutside, compareCodePoints } from "./main.marmot.ts";

function testSummaryBasic(): Check[] {
  const r = summarize("category,amount\r\nfood,1.50\r\n\r\nrent, 100\nfood,2.25\n\n");
  if (r.kind === "err") {
    return [assertTrue(false)];
  }
  return [
    assertEqual(
      renderSummary(r.value),
      '{"rows":3,"categories":[{"category":"food","count":2,"total":"3.75"},{"category":"rent","count":1,"total":"100"}]}',
    ),
  ];
}

function testHeaderOnly(): Check[] {
  const r = summarize("\n  \ncategory,amount\n");
  if (r.kind === "err") {
    return [assertTrue(false)];
  }
  return [assertEqual(renderSummary(r.value), '{"rows":0,"categories":[]}')];
}

function testErrors(): Check[] {
  return [
    assertEqual(summarize(""), err("INVALID_HEADER")),
    assertEqual(summarize("Category,amount\n"), err("INVALID_HEADER")),
    assertEqual(summarize("category,amount\na,1,2\n"), err("INVALID_ROW")),
    assertEqual(summarize("category,amount\n ,1\n"), err("INVALID_ROW")),
    assertEqual(summarize("category,amount\na,1.234\n"), err("INVALID_ROW")),
    assertEqual(summarize("category,amount\na,1.\n"), err("INVALID_ROW")),
    assertEqual(summarize("category,amount\na,+1\n"), err("INVALID_ROW")),
  ];
}

function testNegative(): Check[] {
  const r = summarize("category,amount\nx,-1.25\nx,0.25\n");
  if (r.kind === "err") {
    return [assertTrue(false)];
  }
  return [assertEqual(renderSummary(r.value), '{"rows":2,"categories":[{"category":"x","count":2,"total":"-1.00"}]}')];
}

function testPaths(): Check[] {
  return [
    assertEqual(isOutside("/etc/passwd"), true),
    assertEqual(isOutside("C:\\x.csv"), true),
    assertEqual(isOutside("a/../b.csv"), true),
    assertEqual(isOutside("data/in.csv"), false),
  ];
}

function testCodePointOrder(): Check[] {
  return [
    assertEqual(compareCodePoints("B", "a"), -1),
    assertEqual(compareCodePoints("\uFF21", "\uD83D\uDE00"), -1),
    assertEqual(compareCodePoints("ab", "a"), 1),
  ];
}

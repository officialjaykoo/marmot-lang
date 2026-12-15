// marmot: TS syntax, no async/Promise/npm
// Tests are literal input and expected output: no computing the expected value with the code under test.
import { buildIndex, titleOf, isOutside, isIndexed, stripTrailingSlashes } from "./main.marmot.ts";

function testTitleFromHeading(): Check[] {
  return [
    assertEqual(titleOf("a.md", "intro\n#  Hello World  \nmore"), "Hello World"),
    assertEqual(titleOf("x/notes.md", "## Sub\nno title"), "notes"),
    assertEqual(titleOf("x/y.md", "#NoSpace\n# Real"), "Real"),
  ];
}

function testEmptyIndex(): Check[] {
  return [assertEqual(buildIndex([]), "# Index\n\n")];
}

function testSortedIndex(): Check[] {
  return [
    assertEqual(
      buildIndex([
        { path: "a/b.md", content: "# B" },
        { path: "a.md", content: "plain" },
        { path: "sub/INDEX.md", content: "# Sub index" },
      ]),
      "# Index\n\n- [a](a.md)\n- [B](a/b.md)\n- [Sub index](sub/INDEX.md)\n"
    ),
  ];
}

function testFilters(): Check[] {
  return [
    assertEqual(isIndexed("INDEX.md"), false),
    assertEqual(isIndexed("sub/INDEX.md"), true),
    assertEqual(isIndexed("a.MD"), false),
    assertEqual(isIndexed("a.txt"), false),
    assertEqual(isOutside("/etc"), true),
    assertEqual(isOutside("a/../b"), true),
    assertEqual(isOutside("docs"), false),
  ];
}

function testStripTrailingSlashes(): Check[] {
  return [
    assertEqual(stripTrailingSlashes("docs/"), "docs"),
    assertEqual(stripTrailingSlashes("docs//"), "docs"),
    assertEqual(stripTrailingSlashes("a/b"), "a/b"),
  ];
}

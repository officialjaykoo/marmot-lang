// marmot: TS syntax, no async/Promise/npm
// Tests are literal input and expected output: no computing the expected value with the code under test.
import { titleOf, isIndexed, renderIndex, isOutside } from "./main.marmot.ts";

function testTitle(): Check[] {
  return [
    assertEqual(titleOf("a/b.md", "intro\n#  Hello World  \n# Second"), "Hello World"),
    assertEqual(titleOf("a/notes.md", "#no space\ntext"), "notes"),
    assertEqual(titleOf("x.md", ""), "x"),
  ];
}

function testIndexed(): Check[] {
  return [
    assertEqual(isIndexed("INDEX.md"), false),
    assertEqual(isIndexed("sub/INDEX.md"), true),
    assertEqual(isIndexed("a.MD"), false),
    assertEqual(isIndexed("a.txt"), false),
  ];
}

function testRender(): Check[] {
  return [
    assertEqual(renderIndex([]), "# Index\n\n"),
    assertEqual(
      renderIndex([{ path: "a/b.md", text: "# B" }, { path: "a.md", text: "none" }]),
      "# Index\n\n- [a](a.md)\n- [B](a/b.md)\n",
    ),
  ];
}

function testOutside(): Check[] {
  return [
    assertEqual(isOutside("/etc"), true),
    assertEqual(isOutside("docs/../x"), true),
    assertEqual(isOutside("docs"), false),
  ];
}

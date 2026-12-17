// marmot: TS syntax, no async/Promise/npm
// Tests are literal input and expected output: no computing the expected value with the code under test.
import { titleOf, isIndexed, isOutside, renderIndex } from "./main.marmot.ts";

function testTitle(): Check[] {
  return [
    assertEqual(titleOf("a/b.md", ["intro", "#  Hello  ", "# Other"]), "Hello"),
    assertEqual(titleOf("a/b.md", ["#nope", "text"]), "b"),
    assertEqual(titleOf("c.md", []), "c"),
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

function testOutside(): Check[] {
  return [
    assertEqual(isOutside("/etc"), true),
    assertEqual(isOutside("a/../b"), true),
    assertEqual(isOutside("docs"), false),
  ];
}

function testRender(): Check[] {
  return [
    assertEqual(renderIndex([]), "# Index\n\n"),
    assertEqual(
      renderIndex([{ path: "a/b.md", title: "B" }, { path: "a.md", title: "A" }]),
      "# Index\n\n- [A](a.md)\n- [B](a/b.md)\n",
    ),
  ];
}

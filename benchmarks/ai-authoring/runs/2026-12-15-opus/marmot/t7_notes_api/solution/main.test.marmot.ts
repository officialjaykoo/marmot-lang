// marmot: TS syntax, no async/Promise/npm
// Tests are literal input and expected output: no computing the expected value with the code under test.
import { parseNoteInput, parsePatchInput, compareCodePoints, listItems, Note } from "./main.marmot.ts";

function testParseNoteInputValid(): Check[] {
  return [
    assertEqual(parseNoteInput("{\"title\":\"a\",\"body\":\"\"}"), { title: "a", body: "" }),
  ];
}

function testParseNoteInputInvalid(): Check[] {
  return [
    assertTrue(parseNoteInput("{\"title\":\"\",\"body\":\"x\"}") === undefined),
    assertTrue(parseNoteInput("{\"title\":1,\"body\":\"x\"}") === undefined),
    assertTrue(parseNoteInput("{\"title\":\"a\"}") === undefined),
    assertTrue(parseNoteInput("not json") === undefined),
    assertTrue(parseNoteInput("[1]") === undefined),
    assertTrue(parseNoteInput("{\"title\":\"" + "x".repeat(81) + "\",\"body\":\"\"}") === undefined),
  ];
}

function testParsePatchInput(): Check[] {
  return [
    assertEqual(parsePatchInput("{\"title\":\"a\",\"body\":\"b\",\"expected_version\":2}"), { title: "a", body: "b", expectedVersion: 2 }),
    assertTrue(parsePatchInput("{\"title\":\"a\",\"body\":\"b\",\"expected_version\":1.5}") === undefined),
    assertTrue(parsePatchInput("{\"title\":\"a\",\"body\":\"b\",\"expected_version\":\"1\"}") === undefined),
    assertTrue(parsePatchInput("{\"title\":\"a\",\"body\":\"b\"}") === undefined),
  ];
}

function testCompareCodePoints(): Check[] {
  return [
    assertEqual(compareCodePoints("a", "b"), -1),
    assertEqual(compareCodePoints("B", "a"), -1),
    assertEqual(compareCodePoints("ab", "a"), 1),
    assertEqual(compareCodePoints("\u{1F600}", "！"), 1),
  ];
}

function testListItems(): Check[] {
  const all: Note[] = [
    { id: "2", title: "beta", body: "x", version: 1 },
    { id: "3", title: "alpha", body: "y", version: 2 },
    { id: "1", title: "beta", body: "z", version: 1 },
  ];
  return [
    assertEqual(listItems(all, undefined), [
      { id: "3", title: "alpha", version: 2 },
      { id: "1", title: "beta", version: 1 },
      { id: "2", title: "beta", version: 1 },
    ]),
    assertEqual(listItems(all, "et"), [
      { id: "1", title: "beta", version: 1 },
      { id: "2", title: "beta", version: 1 },
    ]),
    assertEqual(listItems(all, "Al"), []),
  ];
}

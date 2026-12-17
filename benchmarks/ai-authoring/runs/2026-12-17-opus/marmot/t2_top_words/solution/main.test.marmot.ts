// marmot: TS syntax, no async/Promise/npm
// Tests are literal input and expected output: no computing the expected value with the code under test.
import { top_words } from "./main.marmot.ts";

function testBasic(): Check[] {
  return [
    assertEqual(top_words("The cat and the hat. THE end!", 2), ok({
      total_words: 7,
      unique_words: 5,
      top: [{ word: "the", count: 3 }, { word: "and", count: 1 }],
    })),
  ];
}

function testSeparators(): Check[] {
  return [
    assertEqual(top_words("a b_c-de café 42 x9", 10), ok({
      total_words: 4,
      unique_words: 4,
      top: [{ word: "42", count: 1 }, { word: "caf", count: 1 }, { word: "de", count: 1 }, { word: "x9", count: 1 }],
    })),
  ];
}

function testEmpty(): Check[] {
  return [
    assertEqual(top_words("", 5), ok({ total_words: 0, unique_words: 0, top: [] })),
    assertEqual(top_words("a b !", 5), ok({ total_words: 0, unique_words: 0, top: [] })),
  ];
}

function testInvalidLimit(): Check[] {
  return [
    assertEqual(top_words("hi", 0), err("INVALID_LIMIT")),
    assertEqual(top_words("hi", 51), err("INVALID_LIMIT")),
  ];
}

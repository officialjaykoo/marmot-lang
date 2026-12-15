// marmot: TS syntax, no async/Promise/npm
// Tests are literal input and expected output: no computing the expected value with the code under test.
import { top_words } from "./main.marmot.ts";

function testBasic(): Check[] {
  return [
    assertEqual(top_words("The cat and the hat. THE end, a cat!", 2), ok({
      total_words: 8,
      unique_words: 5,
      top: [{ word: "the", count: 3 }, { word: "cat", count: 2 }],
    })),
  ];
}

function testTieOrderAndSeparators(): Check[] {
  return [
    assertEqual(top_words("bb_aa-cc café x9 9x", 10), ok({
      total_words: 6,
      unique_words: 6,
      top: [
        { word: "9x", count: 1 },
        { word: "aa", count: 1 },
        { word: "bb", count: 1 },
        { word: "caf", count: 1 },
        { word: "cc", count: 1 },
        { word: "x9", count: 1 },
      ],
    })),
  ];
}

function testEmpty(): Check[] {
  return [
    assertEqual(top_words("", 5), ok({ total_words: 0, unique_words: 0, top: [] })),
    assertEqual(top_words("a b ! c", 5), ok({ total_words: 0, unique_words: 0, top: [] })),
  ];
}

function testInvalidLimit(): Check[] {
  return [
    assertEqual(top_words("hello", 0), err("INVALID_LIMIT")),
    assertEqual(top_words("hello", 51), err("INVALID_LIMIT")),
    assertEqual(top_words("hello hello", 50), ok({ total_words: 2, unique_words: 1, top: [{ word: "hello", count: 2 }] })),
  ];
}

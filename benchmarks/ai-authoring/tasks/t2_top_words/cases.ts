import { assertEqual, expectErr, expectOk } from "../../harness/assert.ts";
import type { TaskCases, TaskInstance } from "../../harness/types.ts";

async function top(t: TaskInstance, text: string, limit: number): Promise<unknown> {
  return expectOk(await t.callFn("top_words", { text, limit }));
}

const tasks: TaskCases = {
  taskId: "t2_top_words",
  cases: [
    {
      name: "top_words counts words case-insensitively and sorts by count descending",
      async run(t) {
        assertEqual(
          await top(t, "The cat and the dog and THE bird", 10),
          {
            total_words: 8,
            unique_words: 5,
            top: [
              { word: "the", count: 3 },
              { word: "and", count: 2 },
              { word: "bird", count: 1 },
              { word: "cat", count: 1 },
              { word: "dog", count: 1 },
            ],
          },
          "result",
        );
      },
    },
    {
      name: "top_words breaks count ties by word ascending",
      async run(t) {
        assertEqual(
          await top(t, "pear apple mango apple pear mango zz", 10),
          {
            total_words: 7,
            unique_words: 4,
            top: [
              { word: "apple", count: 2 },
              { word: "mango", count: 2 },
              { word: "pear", count: 2 },
              { word: "zz", count: 1 },
            ],
          },
          "result",
        );
      },
    },
    {
      name: "top_words truncates top to limit but still counts all words",
      async run(t) {
        assertEqual(
          await top(t, "aa bb bb cc cc cc dd", 2),
          {
            total_words: 7,
            unique_words: 4,
            top: [
              { word: "cc", count: 3 },
              { word: "bb", count: 2 },
            ],
          },
          "result",
        );
      },
    },
    {
      name: "top_words drops words shorter than 2 characters",
      async run(t) {
        assertEqual(
          await top(t, "a I x ok ok b 7 42", 10),
          {
            total_words: 3,
            unique_words: 2,
            top: [
              { word: "ok", count: 2 },
              { word: "42", count: 1 },
            ],
          },
          "result",
        );
      },
    },
    {
      name: "top_words splits on punctuation and underscore and keeps digits in words",
      async run(t) {
        assertEqual(
          await top(t, "foo_bar,foo-bar.foo!  v2 v2 2v", 10),
          {
            total_words: 8,
            unique_words: 4,
            top: [
              { word: "foo", count: 3 },
              { word: "bar", count: 2 },
              { word: "v2", count: 2 },
              { word: "2v", count: 1 },
            ],
          },
          "result",
        );
      },
    },
    {
      name: "top_words treats non-ASCII letters as separators",
      async run(t) {
        assertEqual(
          await top(t, "café naïve 안녕hello세상 hello", 10),
          {
            total_words: 5,
            unique_words: 4,
            top: [
              { word: "hello", count: 2 },
              { word: "caf", count: 1 },
              { word: "na", count: 1 },
              { word: "ve", count: 1 },
            ],
          },
          "result",
        );
      },
    },
    {
      name: "top_words returns zeros and an empty list for empty text",
      async run(t) {
        assertEqual(await top(t, "", 5), { total_words: 0, unique_words: 0, top: [] }, "result");
      },
    },
    {
      name: "top_words returns zeros when no word is long enough",
      async run(t) {
        assertEqual(
          await top(t, "a b c ... ! 1 2", 5),
          { total_words: 0, unique_words: 0, top: [] },
          "result",
        );
      },
    },
    {
      name: "top_words accepts limits 1 and 50",
      async run(t) {
        assertEqual(
          await top(t, "xx yy yy", 1),
          { total_words: 3, unique_words: 2, top: [{ word: "yy", count: 2 }] },
          "limit 1",
        );
        const words = Array.from({ length: 60 }, (_, i) => `w${String(i).padStart(2, "0")}`);
        const out = (await top(t, words.join(" "), 50)) as { top: unknown[]; unique_words: number };
        assertEqual(out.top.length, 50, "top length at limit 50");
        assertEqual(out.unique_words, 60, "unique_words");
      },
    },
    {
      name: "top_words rejects limit 0 with INVALID_LIMIT",
      async run(t) {
        expectErr(await t.callFn("top_words", { text: "hello world", limit: 0 }), "INVALID_LIMIT");
      },
    },
    {
      name: "top_words rejects negative limits with INVALID_LIMIT",
      async run(t) {
        expectErr(await t.callFn("top_words", { text: "hello", limit: -3 }), "INVALID_LIMIT");
      },
    },
    {
      name: "top_words rejects limit 51 with INVALID_LIMIT",
      async run(t) {
        expectErr(await t.callFn("top_words", { text: "hello", limit: 51 }), "INVALID_LIMIT");
      },
    },
  ],
};

export default tasks;

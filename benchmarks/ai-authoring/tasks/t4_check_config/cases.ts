import { assertEqual, expectOk } from "../../harness/assert.ts";
import type { TaskCases, TaskInstance } from "../../harness/types.ts";

type Err = { path: string; code: string };

async function check(t: TaskInstance, text: string): Promise<unknown> {
  return expectOk(await t.callFn("check_config", { text }));
}

function invalid(errors: Err[]): { valid: false; errors: Err[] } {
  return { valid: false, errors };
}

const tasks: TaskCases = {
  taskId: "t4_check_config",
  cases: [
    {
      name: "check_config accepts a valid config",
      async run(t) {
        assertEqual(
          await check(t, '{"name":"api","port":8080,"tags":["a","b"]}'),
          { valid: true, errors: [] },
          "result",
        );
      },
    },
    {
      name: "check_config accepts a config without tags and the port bounds 1 and 65535",
      async run(t) {
        assertEqual(await check(t, '{"name":"x","port":1}'), { valid: true, errors: [] }, "port 1");
        assertEqual(
          await check(t, '{"port":65535,"name":"x","tags":[]}'),
          { valid: true, errors: [] },
          "port 65535",
        );
      },
    },
    {
      name: "check_config reports INVALID_JSON alone for text that is not JSON",
      async run(t) {
        const expected = invalid([{ path: "", code: "INVALID_JSON" }]);
        assertEqual(await check(t, '{"name": '), expected, "truncated");
        assertEqual(await check(t, ""), expected, "empty");
        assertEqual(await check(t, "not json"), expected, "garbage");
      },
    },
    {
      name: "check_config reports NOT_OBJECT alone for an array top level",
      async run(t) {
        assertEqual(
          await check(t, '[{"name":"a","port":1}]'),
          invalid([{ path: "", code: "NOT_OBJECT" }]),
          "result",
        );
      },
    },
    {
      name: "check_config reports NOT_OBJECT for null, number, string and boolean top levels",
      async run(t) {
        const expected = invalid([{ path: "", code: "NOT_OBJECT" }]);
        for (const text of ["null", "42", '"hello"', "true"]) {
          assertEqual(await check(t, text), expected, `text ${text}`);
        }
      },
    },
    {
      name: "check_config reports a missing name before a missing port",
      async run(t) {
        assertEqual(
          await check(t, "{}"),
          invalid([
            { path: "name", code: "MISSING_FIELD" },
            { path: "port", code: "MISSING_FIELD" },
          ]),
          "result",
        );
      },
    },
    {
      name: "check_config reports WRONG_TYPE for a non-string name, including null",
      async run(t) {
        for (const name of ["123", "null", "true", '["a"]']) {
          assertEqual(
            await check(t, `{"name":${name},"port":80}`),
            invalid([{ path: "name", code: "WRONG_TYPE" }]),
            `name ${name}`,
          );
        }
      },
    },
    {
      name: "check_config reports EMPTY_STRING for a blank name",
      async run(t) {
        assertEqual(
          await check(t, '{"name":"   ","port":80}'),
          invalid([{ path: "name", code: "EMPTY_STRING" }]),
          "spaces",
        );
        assertEqual(
          await check(t, '{"name":"","port":80}'),
          invalid([{ path: "name", code: "EMPTY_STRING" }]),
          "empty",
        );
      },
    },
    {
      name: "check_config reports NOT_INTEGER for port 3.5",
      async run(t) {
        assertEqual(
          await check(t, '{"name":"a","port":3.5}'),
          invalid([{ path: "port", code: "NOT_INTEGER" }]),
          "result",
        );
      },
    },
    {
      name: "check_config reports OUT_OF_RANGE for ports 70000, 65536, 0 and -1",
      async run(t) {
        for (const port of ["70000", "65536", "0", "-1"]) {
          assertEqual(
            await check(t, `{"name":"a","port":${port}}`),
            invalid([{ path: "port", code: "OUT_OF_RANGE" }]),
            `port ${port}`,
          );
        }
      },
    },
    {
      name: 'check_config reports WRONG_TYPE for port "80" (a string) and port null',
      async run(t) {
        for (const port of ['"80"', "null", "false"]) {
          assertEqual(
            await check(t, `{"name":"a","port":${port}}`),
            invalid([{ path: "port", code: "WRONG_TYPE" }]),
            `port ${port}`,
          );
        }
      },
    },
    {
      name: "check_config reports tags that are not an array as WRONG_TYPE at tags",
      async run(t) {
        for (const tags of ['"a"', "null", '{"0":"a"}', "5"]) {
          assertEqual(
            await check(t, `{"name":"a","port":80,"tags":${tags}}`),
            invalid([{ path: "tags", code: "WRONG_TYPE" }]),
            `tags ${tags}`,
          );
        }
      },
    },
    {
      name: "check_config reports each non-string tag item with its index path",
      async run(t) {
        assertEqual(
          await check(t, '{"name":"a","port":80,"tags":["ok",1,"fine",null,["x"],{"k":1},"z"]}'),
          invalid([
            { path: "tags.1", code: "WRONG_TYPE" },
            { path: "tags.3", code: "WRONG_TYPE" },
            { path: "tags.4", code: "WRONG_TYPE" },
            { path: "tags.5", code: "WRONG_TYPE" },
          ]),
          "result",
        );
      },
    },
    {
      name: "check_config reports unknown keys in code point order",
      async run(t) {
        assertEqual(
          await check(t, '{"zeta":1,"name":"a","b":2,"_x":3,"port":80,"B":4,"a1":5}'),
          invalid([
            { path: "B", code: "UNKNOWN_FIELD" },
            { path: "_x", code: "UNKNOWN_FIELD" },
            { path: "a1", code: "UNKNOWN_FIELD" },
            { path: "b", code: "UNKNOWN_FIELD" },
            { path: "zeta", code: "UNKNOWN_FIELD" },
          ]),
          "result",
        );
      },
    },
    {
      name: "check_config reports name, port, tags and unknown field errors in that order",
      async run(t) {
        assertEqual(
          await check(t, '{"extra":true,"tags":[1],"port":"x","name":null,"another":1}'),
          invalid([
            { path: "name", code: "WRONG_TYPE" },
            { path: "port", code: "WRONG_TYPE" },
            { path: "tags.0", code: "WRONG_TYPE" },
            { path: "another", code: "UNKNOWN_FIELD" },
            { path: "extra", code: "UNKNOWN_FIELD" },
          ]),
          "result",
        );
      },
    },
  ],
};

export default tasks;

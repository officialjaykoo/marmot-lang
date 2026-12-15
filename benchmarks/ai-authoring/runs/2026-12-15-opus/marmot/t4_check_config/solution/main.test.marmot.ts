// marmot: TS syntax, no async/Promise/npm
// Tests are literal input and expected output: no computing the expected value with the code under test.
import { check_config } from "./main.marmot.ts";

function testValid(): Check[] {
  return [
    assertEqual(check_config('{"name":"api","port":8080,"tags":["a","b"]}'), ok({ valid: true, errors: [] })),
    assertEqual(check_config('{"name":"api","port":1}'), ok({ valid: true, errors: [] })),
  ];
}

function testWholeDocument(): Check[] {
  return [
    assertEqual(check_config(""), ok({ valid: false, errors: [{ path: "", code: "INVALID_JSON" }] })),
    assertEqual(check_config("{"), ok({ valid: false, errors: [{ path: "", code: "INVALID_JSON" }] })),
    assertEqual(check_config("[]"), ok({ valid: false, errors: [{ path: "", code: "NOT_OBJECT" }] })),
    assertEqual(check_config("null"), ok({ valid: false, errors: [{ path: "", code: "NOT_OBJECT" }] })),
  ];
}

function testFields(): Check[] {
  return [
    assertEqual(
      check_config("{}"),
      ok({ valid: false, errors: [{ path: "name", code: "MISSING_FIELD" }, { path: "port", code: "MISSING_FIELD" }] }),
    ),
    assertEqual(
      check_config('{"name":null,"port":"80"}'),
      ok({ valid: false, errors: [{ path: "name", code: "WRONG_TYPE" }, { path: "port", code: "WRONG_TYPE" }] }),
    ),
    assertEqual(
      check_config('{"name":"  ","port":3.5}'),
      ok({ valid: false, errors: [{ path: "name", code: "EMPTY_STRING" }, { path: "port", code: "NOT_INTEGER" }] }),
    ),
    assertEqual(
      check_config('{"name":"x","port":65536,"tags":null}'),
      ok({ valid: false, errors: [{ path: "port", code: "OUT_OF_RANGE" }, { path: "tags", code: "WRONG_TYPE" }] }),
    ),
    assertEqual(
      check_config('{"zeta":1,"name":"x","port":0,"tags":["a",1,"b",null],"Alpha":2,"beta":3}'),
      ok({
        valid: false,
        errors: [
          { path: "port", code: "OUT_OF_RANGE" },
          { path: "tags.1", code: "WRONG_TYPE" },
          { path: "tags.3", code: "WRONG_TYPE" },
          { path: "Alpha", code: "UNKNOWN_FIELD" },
          { path: "beta", code: "UNKNOWN_FIELD" },
          { path: "zeta", code: "UNKNOWN_FIELD" },
        ],
      }),
    ),
  ];
}

// marmot: TS syntax, no async/Promise/npm
// Tests are literal input and expected output: no computing the expected value with the code under test.
import { check_config } from "./main.marmot.ts";

function testValid(): Check[] {
  return [
    assertEqual(check_config('{"name":"app","port":8080,"tags":["a","b"]}'), ok({ valid: true, errors: [] })),
    assertEqual(check_config('{"name":"app","port":1}'), ok({ valid: true, errors: [] })),
  ];
}

function testWholeDocument(): Check[] {
  return [
    assertEqual(check_config(""), ok({ valid: false, errors: [{ path: "", code: "INVALID_JSON" }] })),
    assertEqual(check_config("{"), ok({ valid: false, errors: [{ path: "", code: "INVALID_JSON" }] })),
    assertEqual(check_config("[1]"), ok({ valid: false, errors: [{ path: "", code: "NOT_OBJECT" }] })),
    assertEqual(check_config("null"), ok({ valid: false, errors: [{ path: "", code: "NOT_OBJECT" }] })),
  ];
}

function testFields(): Check[] {
  return [
    assertEqual(check_config("{}"), ok({ valid: false, errors: [{ path: "name", code: "MISSING_FIELD" }, { path: "port", code: "MISSING_FIELD" }] })),
    assertEqual(check_config('{"name":null,"port":"80"}'), ok({ valid: false, errors: [{ path: "name", code: "WRONG_TYPE" }, { path: "port", code: "WRONG_TYPE" }] })),
    assertEqual(check_config('{"name":"  ","port":3.5}'), ok({ valid: false, errors: [{ path: "name", code: "EMPTY_STRING" }, { path: "port", code: "NOT_INTEGER" }] })),
    assertEqual(check_config('{"name":"a","port":65536,"tags":null}'), ok({ valid: false, errors: [{ path: "port", code: "OUT_OF_RANGE" }, { path: "tags", code: "WRONG_TYPE" }] })),
    assertEqual(check_config('{"name":"a","port":0,"tags":["x",1,"y",null]}'), ok({ valid: false, errors: [{ path: "port", code: "OUT_OF_RANGE" }, { path: "tags.1", code: "WRONG_TYPE" }, { path: "tags.3", code: "WRONG_TYPE" }] })),
    assertEqual(check_config('{"z":1,"name":"a","b":2,"port":80,"B":3}'), ok({ valid: false, errors: [{ path: "B", code: "UNKNOWN_FIELD" }, { path: "b", code: "UNKNOWN_FIELD" }, { path: "z", code: "UNKNOWN_FIELD" }] })),
  ];
}

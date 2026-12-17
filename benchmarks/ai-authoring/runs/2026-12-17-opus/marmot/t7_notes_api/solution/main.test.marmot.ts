// marmot: TS syntax, no async/Promise/npm
// Tests are literal input and expected output: no computing the expected value with the code under test.
import { validateInput, parseExpectedVersion, compareCodePoints, charCount, errorBody } from "./main.marmot.ts";

function testValidateOk(): Check[] {
  const r = validateInput(`{"title":"Hi","body":""}`);
  return [assertEqual(r.kind, "ok")];
}

function testValidateErrors(): Check[] {
  return [
    assertEqual(validateInput(`{"title":"","body":"x"}`).kind, "err"),
    assertEqual(validateInput(`{"body":"x"}`).kind, "err"),
    assertEqual(validateInput(`{"title":5,"body":"x"}`).kind, "err"),
    assertEqual(validateInput(`{"title":"a"}`).kind, "err"),
    assertEqual(validateInput(`[1]`).kind, "err"),
    assertEqual(validateInput(`not json`).kind, "err"),
  ];
}

function testExpectedVersion(): Check[] {
  return [
    assertEqual(parseExpectedVersion(`{"expected_version":3}`).kind, "ok"),
    assertEqual(parseExpectedVersion(`{"expected_version":1.5}`).kind, "err"),
    assertEqual(parseExpectedVersion(`{"expected_version":"1"}`).kind, "err"),
    assertEqual(parseExpectedVersion(`{}`).kind, "err"),
  ];
}

function testOrdering(): Check[] {
  return [
    assertEqual(compareCodePoints("a", "b"), -1),
    assertEqual(compareCodePoints("B", "a"), -1),
    assertEqual(compareCodePoints("ab", "a"), 1),
    assertEqual(compareCodePoints("x", "x"), 0),
    assertEqual(compareCodePoints("😀", "￿"), 1),
    assertEqual(charCount("😀"), 1),
  ];
}

function testErrorBody(): Check[] {
  return [assertEqual(errorBody("E", "m"), `{"error":{"code":"E","message":"m"}}`)];
}

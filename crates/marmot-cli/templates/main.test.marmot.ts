// marmot: TS syntax, no async/Promise/npm
// Tests are literal input and expected output: no computing the expected value with the code under test.
import { greet } from "./main.marmot.ts";

function testGreetWorld(): Check[] {
  return [assertEqual(greet("world"), "Hello, world!")];
}

function testGreetName(): Check[] {
  return [assertEqual(greet("Ada"), "Hello, Ada!"), assertEqual(greet(""), "Hello, !")];
}

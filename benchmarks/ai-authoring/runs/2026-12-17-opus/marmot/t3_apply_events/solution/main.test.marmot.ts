// marmot: TS syntax, no async/Promise/npm
// Tests are literal input and expected output: no computing the expected value with the code under test.
import { apply_events } from "./main.marmot.ts";

function testHappyPath(): Check[] {
  const r = apply_events("PENDING", ["pay", "ship", "deliver"]);
  return [assertEqual(r, ok({ state: "DELIVERED", history: ["PAID", "SHIPPED", "DELIVERED"], steps: 3 }))];
}

function testNoEvents(): Check[] {
  return [assertEqual(apply_events("SHIPPED", []), ok({ state: "SHIPPED", history: [], steps: 0 }))];
}

function testCancel(): Check[] {
  return [
    assertEqual(apply_events("PAID", ["cancel"]), ok({ state: "CANCELLED", history: ["CANCELLED"], steps: 1 })),
  ];
}

function testErrors(): Check[] {
  return [
    assertEqual(apply_events("pending", ["pay"]), err("INVALID_STATE")),
    assertEqual(apply_events("PENDING", ["pay", "Ship"]), err("UNKNOWN_EVENT")),
    assertEqual(apply_events("PENDING", ["deliver", "bogus"]), err("UNKNOWN_EVENT")),
    assertEqual(apply_events("SHIPPED", ["cancel"]), err("INVALID_TRANSITION")),
    assertEqual(apply_events("DELIVERED", ["pay"]), err("INVALID_TRANSITION")),
  ];
}

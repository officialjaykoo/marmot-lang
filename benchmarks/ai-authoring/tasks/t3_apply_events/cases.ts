import { assertEqual, expectErr, expectOk } from "../../harness/assert.ts";
import type { TaskCases } from "../../harness/types.ts";

const tasks: TaskCases = {
  taskId: "t3_apply_events",
  cases: [
    {
      name: "apply_events runs the happy path PENDING to DELIVERED",
      async run(t) {
        const out = expectOk(
          await t.callFn("apply_events", {
            initial: "PENDING",
            events: ["pay", "ship", "deliver"],
          }),
        );
        assertEqual(
          out,
          { state: "DELIVERED", history: ["PAID", "SHIPPED", "DELIVERED"], steps: 3 },
          "result",
        );
      },
    },
    {
      name: "apply_events with no events keeps the initial state",
      async run(t) {
        const out = expectOk(await t.callFn("apply_events", { initial: "SHIPPED", events: [] }));
        assertEqual(out, { state: "SHIPPED", history: [], steps: 0 }, "result");
      },
    },
    {
      name: "apply_events starts from a later state",
      async run(t) {
        const out = expectOk(
          await t.callFn("apply_events", { initial: "PAID", events: ["ship", "deliver"] }),
        );
        assertEqual(
          out,
          { state: "DELIVERED", history: ["SHIPPED", "DELIVERED"], steps: 2 },
          "result",
        );
      },
    },
    {
      name: "apply_events cancels from PENDING",
      async run(t) {
        const out = expectOk(
          await t.callFn("apply_events", { initial: "PENDING", events: ["cancel"] }),
        );
        assertEqual(out, { state: "CANCELLED", history: ["CANCELLED"], steps: 1 }, "result");
      },
    },
    {
      name: "apply_events cancels from PAID",
      async run(t) {
        const out = expectOk(
          await t.callFn("apply_events", { initial: "PENDING", events: ["pay", "cancel"] }),
        );
        assertEqual(
          out,
          { state: "CANCELLED", history: ["PAID", "CANCELLED"], steps: 2 },
          "result",
        );
      },
    },
    {
      name: "apply_events rejects an unknown initial state with INVALID_STATE",
      async run(t) {
        expectErr(
          await t.callFn("apply_events", { initial: "pending", events: ["pay"] }),
          "INVALID_STATE",
        );
        expectErr(await t.callFn("apply_events", { initial: "", events: [] }), "INVALID_STATE");
      },
    },
    {
      name: "apply_events rejects an unknown event name with UNKNOWN_EVENT",
      async run(t) {
        expectErr(
          await t.callFn("apply_events", { initial: "PENDING", events: ["pay", "refund"] }),
          "UNKNOWN_EVENT",
        );
        expectErr(
          await t.callFn("apply_events", { initial: "PENDING", events: ["Pay"] }),
          "UNKNOWN_EVENT",
        );
      },
    },
    {
      name: "apply_events checks every event name before applying any (UNKNOWN_EVENT beats INVALID_TRANSITION)",
      async run(t) {
        expectErr(
          await t.callFn("apply_events", { initial: "PENDING", events: ["deliver", "refund"] }),
          "UNKNOWN_EVENT",
        );
      },
    },
    {
      name: "apply_events reports INVALID_STATE before UNKNOWN_EVENT",
      async run(t) {
        expectErr(
          await t.callFn("apply_events", { initial: "LOST", events: ["refund"] }),
          "INVALID_STATE",
        );
      },
    },
    {
      name: "apply_events rejects skipping a step with INVALID_TRANSITION",
      async run(t) {
        expectErr(
          await t.callFn("apply_events", { initial: "PENDING", events: ["ship"] }),
          "INVALID_TRANSITION",
        );
      },
    },
    {
      name: "apply_events rejects cancelling a shipped order with INVALID_TRANSITION",
      async run(t) {
        expectErr(
          await t.callFn("apply_events", { initial: "PENDING", events: ["pay", "ship", "cancel"] }),
          "INVALID_TRANSITION",
        );
      },
    },
    {
      name: "apply_events rejects any event after a final state with INVALID_TRANSITION",
      async run(t) {
        expectErr(
          await t.callFn("apply_events", { initial: "CANCELLED", events: ["pay"] }),
          "INVALID_TRANSITION",
        );
        expectErr(
          await t.callFn("apply_events", { initial: "DELIVERED", events: ["cancel"] }),
          "INVALID_TRANSITION",
        );
        expectErr(
          await t.callFn("apply_events", { initial: "PENDING", events: ["pay", "pay"] }),
          "INVALID_TRANSITION",
        );
      },
    },
  ],
};

export default tasks;

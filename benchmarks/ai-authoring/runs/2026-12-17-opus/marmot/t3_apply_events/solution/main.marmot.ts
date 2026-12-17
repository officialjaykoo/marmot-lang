// marmot: TS syntax, no async/Promise/npm
// Intent: see intent.md. Tests: main.test.marmot.ts.

export type Output = { state: string; history: string[]; steps: int };

const STATES: string[] = ["PENDING", "PAID", "SHIPPED", "DELIVERED", "CANCELLED"];
const EVENTS: string[] = ["pay", "ship", "deliver", "cancel"];

function transition(state: string, event: string): string {
  if (state === "PENDING" && event === "pay") return "PAID";
  if (state === "PAID" && event === "ship") return "SHIPPED";
  if (state === "SHIPPED" && event === "deliver") return "DELIVERED";
  if ((state === "PENDING" || state === "PAID") && event === "cancel") return "CANCELLED";
  return "";
}

export function apply_events(
  initial: string,
  events: string[],
): Result<Output, "INVALID_STATE" | "UNKNOWN_EVENT" | "INVALID_TRANSITION"> {
  if (!STATES.includes(initial)) return err("INVALID_STATE");
  for (const e of events) {
    if (!EVENTS.includes(e)) return err("UNKNOWN_EVENT");
  }
  let state = initial;
  const history: string[] = [];
  for (const e of events) {
    const next = transition(state, e);
    if (next === "") return err("INVALID_TRANSITION");
    state = next;
    history.push(state);
  }
  return ok({ state: state, history: history, steps: history.length });
}

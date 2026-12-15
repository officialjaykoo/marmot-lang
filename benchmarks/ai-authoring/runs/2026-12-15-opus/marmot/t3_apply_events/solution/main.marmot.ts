// marmot: TS syntax, no async/Promise/npm
// Intent: see intent.md. Tests: main.test.marmot.ts. Receipt of the last verified build: VERIFIED.md.

type Output = { state: string; history: string[]; steps: int };
type ApplyError = "INVALID_STATE" | "UNKNOWN_EVENT" | "INVALID_TRANSITION";

const STATES: string[] = ["PENDING", "PAID", "SHIPPED", "DELIVERED", "CANCELLED"];
const EVENTS: string[] = ["pay", "ship", "deliver", "cancel"];

function transition(state: string, event: string): string | undefined {
  if (state === "PENDING" && event === "pay") return "PAID";
  if (state === "PAID" && event === "ship") return "SHIPPED";
  if (state === "SHIPPED" && event === "deliver") return "DELIVERED";
  if ((state === "PENDING" || state === "PAID") && event === "cancel") return "CANCELLED";
  return undefined;
}

export function apply_events(initial: string, events: string[]): Result<Output, ApplyError> {
  if (!STATES.includes(initial)) return err("INVALID_STATE");
  for (const e of events) {
    if (!EVENTS.includes(e)) return err("UNKNOWN_EVENT");
  }
  let state = initial;
  const history: string[] = [];
  for (const e of events) {
    const next = transition(state, e);
    if (next === undefined) return err("INVALID_TRANSITION");
    state = next;
    history.push(next);
  }
  return ok({ state: state, history: history, steps: events.length });
}

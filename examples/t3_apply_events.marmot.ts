// t3 apply_events: order state machine with closed unions and exhaustive switches.
type State = "PENDING" | "PAID" | "SHIPPED" | "DELIVERED" | "CANCELLED";
type Event = "pay" | "ship" | "deliver" | "cancel";
type Outcome = { state: State; history: State[]; steps: int };
type ApplyError = "INVALID_STATE" | "UNKNOWN_EVENT" | "INVALID_TRANSITION";

function parseState(s: string): Option<State> {
  switch (s) {
    case "PENDING":
    case "PAID":
    case "SHIPPED":
    case "DELIVERED":
    case "CANCELLED":
      return some(s);
    default:
      return none();
  }
}

function parseEvent(s: string): Option<Event> {
  switch (s) {
    case "pay":
    case "ship":
    case "deliver":
    case "cancel":
      return some(s);
    default:
      return none();
  }
}

function next(state: State, event: Event): Option<State> {
  switch (event) {
    case "pay":
      return state === "PENDING" ? some("PAID") : none();
    case "ship":
      return state === "PAID" ? some("SHIPPED") : none();
    case "deliver":
      return state === "SHIPPED" ? some("DELIVERED") : none();
    case "cancel":
      return state === "PENDING" || state === "PAID" ? some("CANCELLED") : none();
  }
}

export function apply_events(initial: string, events: string[]): Result<Outcome, ApplyError> {
  const start = parseState(initial);
  if (start.kind === "none") {
    return err("INVALID_STATE");
  }
  let parsed: Event[] = [];
  for (const name of events) {
    const e = parseEvent(name);
    if (e.kind === "none") {
      return err("UNKNOWN_EVENT");
    }
    parsed = [...parsed, e.value];
  }
  let state = start.value;
  let history: State[] = [];
  for (const e of parsed) {
    const n = next(state, e);
    if (n.kind === "none") {
      return err("INVALID_TRANSITION");
    }
    state = n.value;
    history = [...history, state];
  }
  return ok({ state, history, steps: history.length });
}

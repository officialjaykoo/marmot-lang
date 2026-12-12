class DomainError extends Error {
  readonly code: string;
  constructor(code: string, message: string) {
    super(message);
    this.code = code;
  }
}

const STATES: readonly string[] = ["PENDING", "PAID", "SHIPPED", "DELIVERED", "CANCELLED"];
const EVENTS: readonly string[] = ["pay", "ship", "deliver", "cancel"];

const TRANSITIONS: ReadonlyMap<string, string> = new Map([
  ["PENDING|pay", "PAID"],
  ["PAID|ship", "SHIPPED"],
  ["SHIPPED|deliver", "DELIVERED"],
  ["PENDING|cancel", "CANCELLED"],
  ["PAID|cancel", "CANCELLED"],
]);

export async function apply_events(args: {
  initial: string;
  events: string[];
}): Promise<{ state: string; history: string[]; steps: number }> {
  const { initial, events } = args;
  if (!STATES.includes(initial)) {
    throw new DomainError("INVALID_STATE", `Unknown state: ${initial}`);
  }
  for (const e of events) {
    if (!EVENTS.includes(e)) {
      throw new DomainError("UNKNOWN_EVENT", `Unknown event: ${e}`);
    }
  }
  let state = initial;
  const history: string[] = [];
  for (const e of events) {
    const next = TRANSITIONS.get(`${state}|${e}`);
    if (next === undefined) {
      throw new DomainError("INVALID_TRANSITION", `Cannot apply ${e} in state ${state}`);
    }
    state = next;
    history.push(state);
  }
  return { state, history, steps: events.length };
}

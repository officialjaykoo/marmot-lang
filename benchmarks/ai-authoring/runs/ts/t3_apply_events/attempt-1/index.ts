export class DomainError extends Error {
  readonly code: string;

  constructor(code: string, message: string) {
    super(message);
    this.name = "DomainError";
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
  for (const event of events) {
    if (!EVENTS.includes(event)) {
      throw new DomainError("UNKNOWN_EVENT", `Unknown event: ${event}`);
    }
  }
  let state = initial;
  const history: string[] = [];
  for (const event of events) {
    const next = TRANSITIONS.get(`${state}|${event}`);
    if (next === undefined) {
      throw new DomainError("INVALID_TRANSITION", `Event ${event} is not valid in state ${state}`);
    }
    state = next;
    history.push(state);
  }
  return { state, history, steps: history.length };
}

export type OrderState = "PENDING" | "PAID" | "SHIPPED" | "DELIVERED" | "CANCELLED";
export type OrderEvent = "pay" | "ship" | "deliver" | "cancel";

export interface ApplyEventsResult {
  state: string;
  history: string[];
  steps: number;
}

class DomainError extends Error {
  readonly code: string;
  constructor(code: string, message: string) {
    super(message);
    this.name = "DomainError";
    this.code = code;
  }
}

const STATES: readonly string[] = ["PENDING", "PAID", "SHIPPED", "DELIVERED", "CANCELLED"];
const EVENTS: readonly string[] = ["pay", "ship", "deliver", "cancel"];

const TRANSITIONS: Readonly<Record<string, Readonly<Record<string, OrderState>>>> = {
  PENDING: { pay: "PAID", cancel: "CANCELLED" },
  PAID: { ship: "SHIPPED", cancel: "CANCELLED" },
  SHIPPED: { deliver: "DELIVERED" },
  DELIVERED: {},
  CANCELLED: {},
};

export function apply_events(args: { initial: unknown; events: unknown }): ApplyEventsResult {
  const { initial, events } = args;
  if (typeof initial !== "string") {
    throw new DomainError("INVALID_INPUT", "initial must be a string");
  }
  if (!Array.isArray(events) || !events.every((e): e is string => typeof e === "string")) {
    throw new DomainError("INVALID_INPUT", "events must be an array of strings");
  }
  const evs: string[] = events;

  if (!STATES.includes(initial)) {
    throw new DomainError("INVALID_STATE", `Unknown state: ${initial}`);
  }
  for (const e of evs) {
    if (!EVENTS.includes(e)) {
      throw new DomainError("UNKNOWN_EVENT", `Unknown event: ${e}`);
    }
  }

  let state: string = initial;
  const history: string[] = [];
  for (const e of evs) {
    const next = TRANSITIONS[state]?.[e];
    if (next === undefined) {
      throw new DomainError("INVALID_TRANSITION", `Cannot apply '${e}' in state ${state}`);
    }
    state = next;
    history.push(state);
  }
  return { state, history, steps: history.length };
}

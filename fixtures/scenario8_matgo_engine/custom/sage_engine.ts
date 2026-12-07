export function stepMatchState(args: {
  state: Record<string, unknown>;
  card_id: number;
  current_version: number;
  seed: string;
}): {
  next_state: Record<string, unknown>;
  next_version: number;
  reasoning_mode: "ANCHOR" | "BELIEF_SEARCH";
  done: boolean;
} {
  const rawTurn = args.state.turn;
  const turn = typeof rawTurn === "number" ? rawTurn : 1;
  const rawHand = Array.isArray(args.state.player_hand) ? args.state.player_hand : [];
  const nextHand = rawHand.filter((c) => c !== args.card_id);
  const mode: "ANCHOR" | "BELIEF_SEARCH" = rawHand.length > 1 ? "BELIEF_SEARCH" : "ANCHOR";

  const nextState: Record<string, unknown> = {
    ...args.state,
    turn: turn + 1,
    player_hand: nextHand,
    last_played_card: args.card_id,
    seed: args.seed,
  };

  return {
    next_state: nextState,
    next_version: args.current_version + 1,
    reasoning_mode: mode,
    done: nextHand.length === 0,
  };
}

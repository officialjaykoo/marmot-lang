# Order state machine

## Function `apply_events`

Input:

- `initial`: string, the starting state.
- `events`: array of strings, applied in order.

States: `PENDING`, `PAID`, `SHIPPED`, `DELIVERED`, `CANCELLED`.
Events: `pay`, `ship`, `deliver`, `cancel`. Names are case-sensitive.

Valid transitions (state + event gives the new state):

| State | Event | New state |
| --- | --- | --- |
| `PENDING` | `pay` | `PAID` |
| `PAID` | `ship` | `SHIPPED` |
| `SHIPPED` | `deliver` | `DELIVERED` |
| `PENDING` | `cancel` | `CANCELLED` |
| `PAID` | `cancel` | `CANCELLED` |

Every other combination is invalid (for example `DELIVERED` and `CANCELLED` accept no event, and `SHIPPED` cannot be cancelled).

Domain errors, checked in this order (the first failure wins):

1. `initial` is not one of the five states: `INVALID_STATE`. This is a domain error, not an input-type error.
2. Any name in `events` is not one of the four events: `UNKNOWN_EVENT`. The whole list is checked before any event is applied.
3. An event is applied in a state where it is not a valid transition: `INVALID_TRANSITION`.

Output: `{ state: string, history: string[], steps: int }`

- `state` is the final state.
- `history` holds the state after each event, in order (one entry per event; it does not include `initial`).
- `steps` is the number of events applied.

With no events, `state` equals `initial`, `history` is `[]` and `steps` is 0.

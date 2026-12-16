# Workers (threads that share nothing)

TS's dedicated `Worker`, without shared memory and without an event loop. A worker is a module that runs on its own thread with its own heap; parent and worker exchange messages. Accepted TS gives the TS result (checked against Node: `tests/diff/workers.marmot.ts`). There is no `SharedArrayBuffer`, `Atomics`, `Promise` or `async` (E108, E109).

## Start a worker

```ts
// main.marmot.ts
const w = new Worker(new URL("./square.marmot.ts", import.meta.url), { type: "module" });
w.postMessage(7);
const e = w.receive(); // MessageEvent<int> | ErrorEvent | undefined
if (e !== undefined && e.type === "message") {
  out.push(`${e.data}`); // 49
}

// square.marmot.ts
export function onmessage(e: MessageEvent<int>, self: DedicatedWorkerGlobalScope<int>): void {
  self.postMessage(e.data * e.data);
}
```

- The URL is the module form bundlers and Deno use: `new URL("./w.marmot.ts", import.meta.url)` (or its `.href`), a relative `.marmot.ts` path, and the options `{ type: "module" }`. A plain string path or missing options is E113 with the exact edit.
- The module exports `function onmessage(e: MessageEvent<In>, self: DedicatedWorkerGlobalScope<Out>, …capabilities): void` (not generic; leave `self` out when the worker sends nothing). It is called once per message, in the order they were posted. A module that does not export it is E118.
- `new Worker(…)` has the type `Worker<In, Out>`. A `Worker` comes only from `new Worker`; it is not data (no messages, `json.encode`, `equals`).
- Capabilities: a worker only computes unless it is given capabilities. The ones `onmessage` takes after `self` are passed to `new Worker` after the options, from capabilities the caller holds: `new Worker(url, { type: "module" }, fs, log)`. No capability is needed to start a worker.
- Effects and permissions flow through: `new Worker(…)` has the effects of the module's `onmessage` (`marmot check --effects`), and `marmot.json` permissions bound them (E304). Starting a worker inside a call cycle, or a worker module that starts itself, is E401. A module-level `const` cannot start one (E114).

## Messages

`w.postMessage(msg)` and `self.postMessage(msg)` give the other side its own copy of `msg` (HTML structured clone) and return at once.

- What can be sent: data types (numbers, `int`, strings, booleans, `decimal`, arrays, tuples, records, unions, `Option`, `Map` and `Set`), typed arrays, and Maps with number keys. Not functions, capabilities, workers, class instances (their methods would be lost) or `BufWriter`/`VecDeque`-like values (E201). The message types `In` and `Out` are checked at every `postMessage` (E201).
- Copy or move: the runtime moves every part of the message the sender holds alone (Perceus: the post is its last use) and deep-copies the parts something else still holds. Nobody can tell the two apart, so the result is always the TS copy.
- Inside one thread, reference counts stay non-atomic; a value crosses threads only inside a message, as a graph nothing else holds.

## Transfer

`postMessage(t, [t.buffer])` (or `postMessage(t, { transfer: [t.buffer] })`) moves typed arrays without a copy and leaves the sender's `t` detached (length 0), as in TS:

```ts
const xs = new Float64Array(1_000_000);
w.postMessage(xs, [xs.buffer]); // xs.length is now 0
```

- The transfer list names `.buffer` of local typed array variables, once each (E205), and the call is a statement (E106). `t.buffer` exists only there.
- Transferring changes `t`, so the value rules apply as for `t.fill(0)`: a `t` another name still holds is E217 (copy first: `new Float64Array(t)`).
- When nothing else holds the array, its elements move; otherwise they are copied and `t` alone is detached. A detached or listed-twice buffer at run time stops the program with `DataCloneError` (it cannot be caught).
- A worker owns the event it gets, and the parent owns what `receive` gives: `const t = e.data;`, when that is the only read of `e`'s data (tests such as `e === undefined`, `e.type` and the other fields are fine) and it is not inside a loop the event was made outside of, may be changed in place and transferred back. A round trip moves the same memory both ways:

```ts
// worker
export function onmessage(e: MessageEvent<Float64Array>, self: DedicatedWorkerGlobalScope<Float64Array>): void {
  const t = e.data;
  for (let i = 0; i < t.length; i++) {
    t[i] = t[i] * 2;
  }
  self.postMessage(t, [t.buffer]);
}
// parent
w.postMessage(buf, [buf.buffer]);
const e = w.receive();
if (e !== undefined && e.type === "message") {
  buf = e.data;
}
```

## Events: `w.receive()`

A parent has no event loop to call `w.onmessage`, so it reads the worker's events itself (not in TS; Node's `receiveMessageOnPort` is the closest). `w.receive()` is the next event:

- a `MessageEvent<Out>` (`{ data: Out; type: "message" }`) for each `self.postMessage`, in order;
- an `ErrorEvent` (`{ colno; filename; lineno; message; type: "error" }`) when the worker stopped with an error;
- `undefined` once every posted message has been handled and all its events read, or after the worker ended. It waits only while a posted message is still being handled, so it never waits forever.

`w.onmessage = …`, `w.onerror = …` and `w.onmessageerror = …` are E109 (the fix is the receive loop below); `addEventListener` is E205.

```ts
while (true) {
  const e = w.receive();
  if (e === undefined) break;
  if (e.type === "error") { log.error(e.message); break; }
  results.push(e.data);
}
```

## Errors (the onerror rule)

- An exception `onmessage` does not catch, or a run-time stop inside it (division by zero, an index out of range, stack overflow …), becomes an `ErrorEvent` in its place among the worker's events. `message` is `Uncaught Error: <message>` for an exception (as browsers and Deno write it; `String(err)` after `Uncaught `) and the stop reason for a run-time stop (`division by zero: intDiv(100, 0)`). `filename`, `lineno` and `colno` are where it happened in the worker module. The trace also goes to stderr.
- The worker then ends, as in Deno and Node: the messages still queued are dropped, later `postMessage` calls do nothing, and after the `ErrorEvent`, `receive` gives `undefined`. (A browser keeps the worker running; marmot follows the TS runtimes that end it.) The parent goes on: reading the event is handling it.
- An error inside the parent is not sent to its workers; the program ends as usual.

## Ending

- `self.close()`: the worker ends after the message it is handling; what that message sent still arrives, the queued messages are dropped.
- `w.terminate()`: the queued messages are dropped and `receive` gives `undefined` at once. A message being handled runs to its end (compiled code is not interrupted), but nothing it sends arrives.
- At the end of the program, workers that were not terminated finish the messages they were given; events nobody read are dropped.

## Streaming

Large inputs go through workers in chunks: read with `fs.lines`, post slices (`lines.slice(a, b)` is a new array, so it moves), let workers post any number of results per message, and write in order with a `BufWriter` (`tests/perf/programs/wkstream.marmot.ts`):

```ts
for (let c = 0; c < chunks; c++) {
  workers[c % 4]?.postMessage({ chunk: c, lines: lines.slice(c * size, (c + 1) * size) });
}
for (let c = 0; c < chunks; c++) {
  const e = workers[c % 4]?.receive();
  if (e === undefined || e.type === "error") return fail(c);
  out.writeLine(json.toString(json.encode(e.data)));
}
```

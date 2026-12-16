// Workers: `new Worker(new URL(…, import.meta.url), { type: "module" })` runs a module's exported
// `onmessage` on its own thread, once per message, in order. Messages are copied (or moved when
// the sender no longer holds them); `w.receive()` reads the worker's events and is `undefined`
// once nothing more can come.
import { Job, Done } from "./w/types.marmot.ts";

function show(e: MessageEvent<int> | ErrorEvent | undefined): string {
  if (e === undefined) {
    return "undefined";
  }
  if (e.type === "error") {
    return `error(${e.message})`;
  }
  return `${e.data}`;
}

export function main(cli: Cli, log: Log): Exit {
  const out: string[] = [];
  const jobs: Job[] = [
    { id: "a", nums: [1, 2, 3], scale: dec.lit("0.5") },
    { id: "b", nums: range(0, 1000), scale: dec.lit("0.01") },
    { id: "c", nums: [], scale: dec.lit("2") },
  ];
  const w = new Worker(new URL("./w/crunch.marmot.ts", import.meta.url), { type: "module" });
  for (const j of jobs) {
    w.postMessage(j);
  }
  for (const j of jobs) {
    const e = w.receive();
    if (e === undefined) {
      out.push("missing");
    } else if (e.type === "error") {
      out.push(e.message);
    } else {
      const d: Done = e.data;
      out.push(`${j.id}=${d.id} ${d.sum} ${dec.toString(d.total)} ${d.tags.get(d.id) ?? -1}`);
    }
  }
  // two workers at once; a third receive has nothing to wait for
  const a = new Worker(new URL("./w/square.marmot.ts", import.meta.url), { type: "module" });
  const b = new Worker(new URL("./w/square.marmot.ts", import.meta.url), { type: "module" });
  a.postMessage(3);
  b.postMessage(4);
  out.push(`${show(b.receive())} ${show(a.receive())} ${show(a.receive())}`);
  // a crash ends only that worker: the error arrives in its place, then nothing more
  const inv = new Worker(new URL("./w/invert.marmot.ts", import.meta.url), { type: "module" });
  inv.postMessage(4);
  inv.postMessage(0);
  inv.postMessage(5);
  out.push(`${show(inv.receive())} ${show(inv.receive())} ${show(inv.receive())}`);
  inv.postMessage(1);
  out.push(show(inv.receive()));
  // an uncaught exception
  const th = new Worker(new URL("./w/thrower.marmot.ts", import.meta.url), { type: "module" });
  th.postMessage("ok");
  th.postMessage("toolong");
  for (let k = 0; k < 3; k++) {
    const e = th.receive();
    out.push(e === undefined ? "undefined" : e.type === "error" ? `${e.message} @${e.lineno}:${e.colno}` : e.data);
  }
  // capabilities go after the options
  const sh = new Worker(new URL("./w/shout.marmot.ts", import.meta.url), { type: "module" }, log);
  sh.postMessage("hi");
  const s = sh.receive();
  out.push(s !== undefined && s.type === "message" ? s.data : "?");
  // streaming: many events per message, read until undefined; close() drops what is queued
  const st = new Worker(new URL("./w/chunks.marmot.ts", import.meta.url), { type: "module" });
  st.postMessage(["alpha", "", "be"]);
  st.postMessage(["gamma", "stop", "never"]);
  st.postMessage(["dropped"]);
  let streamed: string[] = [];
  while (true) {
    const e = st.receive();
    if (e === undefined) {
      break;
    }
    streamed.push(e.type === "message" ? e.data : e.message);
  }
  out.push(streamed.join(","));
  // transfer: the elements move; the sender's array is left detached
  const sum = new Worker(new URL("./w/sums.marmot.ts", import.meta.url), { type: "module" });
  const xs = new Float64Array(4);
  xs.fill(1.5);
  xs[3] = 10;
  sum.postMessage(xs, [xs.buffer]);
  out.push(`after transfer: length ${xs.length}`);
  const back = sum.receive();
  if (back !== undefined && back.type === "message") {
    out.push(`back: ${back.data.join(" ")}`);
  }
  // a copy keeps the sender's array
  const ys = new Float64Array(2);
  ys[0] = 2;
  sum.postMessage(ys);
  const back2 = sum.receive();
  out.push(`copy kept: ${ys.length} ${back2 !== undefined && back2.type === "message" ? back2.data.join(" ") : "?"}`);
  // terminate: queued messages are dropped
  const sk = new Worker(new URL("./w/sink.marmot.ts", import.meta.url), { type: "module" }, log);
  sk.postMessage(1);
  const none = sk.receive();
  sk.terminate();
  sk.postMessage(2);
  out.push(`sink: ${none === undefined ? "undefined" : none.message} ${sk.receive() === undefined}`);
  return { code: 0, stdout: `${out.join("\n")}\n`, stderr: "" };
}

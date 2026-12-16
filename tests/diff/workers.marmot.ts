// Workers give the TS result: structured clone copies, transfer detaches, events come in order,
// an uncaught exception arrives as an ErrorEvent and ends the worker, close and terminate drop
// what is queued. (`w.receive()` is marmot's way to read events without an event loop; the
// driver gives Node the same method.)
type Job = { id: int; name: string; tags: string[]; scores: Map<string, int>; seen: Set<int>; note?: string };

function drain(w: Worker<string, string>): string {
  const out: string[] = [];
  while (true) {
    const e = w.receive();
    if (e === undefined) {
      break;
    }
    out.push(e.type === "message" ? e.data : `error ${e.message}`);
  }
  return out.join(",");
}

function show(j: Job): string {
  const scores: string[] = [];
  for (const [k, v] of j.scores) {
    scores.push(`${k}=${v}`);
  }
  return `${j.id} ${j.name} [${j.tags.join(" ")}] {${scores.join(" ")}} <${[...j.seen].join(" ")}> ${j.note ?? "-"}`;
}

export function main(cli: Cli): Exit {
  const lines: string[] = [];
  // copies: changing what was sent does not change what the worker got, and the reverse
  const rec = new Worker(new URL("./workers/records.marmot.ts", import.meta.url), { type: "module" });
  const scores = new Map<string, int>();
  scores.set("x", 1);
  const job: Job = { id: 1, name: "ünï", tags: ["a", "é"], scores: new Map(scores), seen: new Set<int>([3, 1]) };
  rec.postMessage(job);
  job.tags = [...job.tags, "later"];
  job.note = "changed";
  rec.postMessage({ id: 5, name: "b", tags: [], scores: new Map<string, int>(), seen: new Set<int>(), note: "n" });
  while (true) {
    const e = rec.receive();
    if (e === undefined) {
      break;
    }
    lines.push(e.type === "message" ? show(e.data) : e.message);
  }
  lines.push(`${scores.size} ${show(job)}`);

  // streaming and close
  const words = new Worker(new URL("./workers/words.marmot.ts", import.meta.url), { type: "module" });
  words.postMessage("the quick  brown fox");
  words.postMessage("");
  words.postMessage("stop");
  words.postMessage("never seen");
  lines.push(drain(words));
  words.postMessage("after close");
  lines.push(`[${drain(words)}]`);

  // errors end the worker
  const ch = new Worker(new URL("./workers/checked.marmot.ts", import.meta.url), { type: "module" });
  ch.postMessage(4);
  ch.postMessage(-3);
  ch.postMessage(7);
  const got: string[] = [];
  for (let k = 0; k < 3; k++) {
    const e = ch.receive();
    got.push(e === undefined ? "undefined" : e.type === "error" ? `${e.type}: ${e.message}` : `${e.data}`);
  }
  lines.push(got.join(" | "));

  // transfer: the sender's array is left detached; a copy keeps it
  const sums = new Worker(new URL("./workers/sums.marmot.ts", import.meta.url), { type: "module" });
  const xs = new Float64Array([0.5, 1.25, 3]);
  sums.postMessage(xs, [xs.buffer]);
  lines.push(`after transfer: ${xs.length}`);
  const ys = new Float64Array([1, 2]);
  sums.postMessage(ys, { transfer: [ys.buffer] });
  const zs = new Float64Array([4]);
  sums.postMessage(zs);
  zs[0] = 9;
  lines.push(`kept: ${ys.length} ${zs.length} ${zs[0]}`);
  for (let k = 0; k < 3; k++) {
    const e = sums.receive();
    lines.push(e === undefined ? "undefined" : e.type === "message" ? [...e.data].join(" ") : e.message);
  }

  // a round trip with no copy: the worker changes the array it got and transfers it back
  const dbl = new Worker(new URL("./workers/double.marmot.ts", import.meta.url), { type: "module" });
  let buf = new Float64Array([1, 2.5, -3]);
  for (let k = 0; k < 3; k++) {
    dbl.postMessage(buf, [buf.buffer]);
    const e = dbl.receive();
    if (e !== undefined && e.type === "message") {
      buf = e.data;
    }
  }
  lines.push(`doubled: ${[...buf].join(" ")}`);

  // terminate drops what is queued and ends the events
  const t = new Worker(new URL("./workers/checked.marmot.ts", import.meta.url), { type: "module" });
  t.terminate();
  t.postMessage(1);
  lines.push(`terminated: ${t.receive() === undefined}`);
  return { code: 0, stdout: lines.join("\n") + "\n", stderr: "" };
}

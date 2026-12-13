// Workers: each runs one top-level function per message on its own thread. Messages and
// answers are copied (nothing is shared); a worker answers in the order of its messages.

type Job = { id: string; nums: int[]; scale: decimal };
type Done = { id: string; sum: int; total: decimal; tags: Map<string, int> };

function crunch(job: Job): Done {
  let sum = 0;
  for (const n of job.nums) {
    sum += n * n;
  }
  const tags: Map<string, int> = map.set(map.empty(), job.id, job.nums.length);
  return { id: job.id, sum, total: dec.mul(job.scale, dec.fromInt(sum)), tags };
}

function square(n: int): int {
  return n * n;
}

// crashes on 0 (division by zero): the worker stops, later answers are errors
function invert(n: int): int {
  return intDiv(100, n);
}

function shout(s: string, log: Log): string {
  log.info(`worker got ${s}`);
  return s.toUpperCase();
}

function show(r: Result<int, string>): string {
  return r.kind === "ok" ? `${r.value}` : `err(${r.error})`;
}

export function main(cli: Cli, workers: Workers, log: Log): Exit {
  const jobs: Job[] = [
    { id: "a", nums: [1, 2, 3], scale: dec.lit("0.5") },
    { id: "b", nums: range(0, 1000), scale: dec.lit("0.01") },
    { id: "c", nums: [], scale: dec.lit("2") },
  ];
  const w = workers.start(crunch);
  for (const j of jobs) {
    workers.postMessage(w, j);
  }
  let out: string[] = [];
  for (const j of jobs) {
    const r = workers.receive(w);
    if (r.kind === "ok") {
      const d = r.value;
      out = [...out, `${j.id}=${d.id} ${d.sum} ${dec.toString(d.total)} ${unwrapOr(d.tags.get(d.id), -1)}`];
    } else {
      out = [...out, r.error];
    }
  }
  // two workers at once; a third receive has nothing to wait for
  const a = workers.start(square);
  const b = workers.start(square);
  workers.postMessage(a, 3);
  workers.postMessage(b, 4);
  out = [...out, `${show(workers.receive(b))} ${show(workers.receive(a))} ${show(workers.receive(a))}`];
  // a crash stops only that worker
  const inv = workers.start(invert);
  workers.postMessage(inv, 4);
  workers.postMessage(inv, 0);
  workers.postMessage(inv, 5);
  out = [...out, show(workers.receive(inv)), show(workers.receive(inv)), show(workers.receive(inv))];
  // a worker function's capabilities are given to start
  const sh = workers.start(shout, log);
  workers.postMessage(sh, "hi");
  const s = workers.receive(sh);
  out = [...out, s.kind === "ok" ? s.value : s.error];
  return { code: 0, stdout: `${out.join("\n")}\n`, stderr: "" };
}

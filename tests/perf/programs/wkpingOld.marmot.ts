// wkping written with the worker API before batch 6 (`workers.start`), for A/B against the old build.
function echo(n: int): int {
  return n + 1;
}

export function main(cli: Cli, workers: Workers): Exit {
  const w = workers.start(echo);
  let sum = 0;
  for (let i = 0; i < 200000; i++) {
    workers.postMessage(w, i);
    const r = workers.receive(w);
    if (r.kind === "ok") {
      sum += r.value;
    }
  }
  return { code: 0, stdout: `sum ${sum}\n`, stderr: "" };
}

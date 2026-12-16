// A 4M-element Float64Array (32 MB) goes to a worker and back 20 times, transferred both ways
// (no copy); the worker doubles it in place each time.
export function main(cli: Cli): Exit {
  const n = 4000000;
  let buf = new Float64Array(n);
  for (let i = 0; i < n; i++) {
    buf[i] = i % 1000;
  }
  const w = new Worker(new URL("./w/double.marmot.ts", import.meta.url), { type: "module" });
  for (let k = 0; k < 20; k++) {
    w.postMessage(buf, [buf.buffer]);
    const e = w.receive();
    if (e === undefined || e.type === "error") {
      return { code: 1, stdout: "", stderr: "worker failed\n" };
    }
    buf = e.data;
  }
  let sum = 0;
  for (let i = 0; i < n; i++) {
    sum += buf[i];
  }
  return { code: 0, stdout: `length ${buf.length} sum ${sum}\n`, stderr: "" };
}

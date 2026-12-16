// 200k round trips of a small message to one worker: the cost of postMessage + receive.
export function main(cli: Cli): Exit {
  const w = new Worker(new URL("./w/echo.marmot.ts", import.meta.url), { type: "module" });
  let sum = 0;
  for (let i = 0; i < 200000; i++) {
    w.postMessage(i);
    const e = w.receive();
    if (e !== undefined && e.type === "message") {
      sum += e.data;
    }
  }
  return { code: 0, stdout: `sum ${sum}\n`, stderr: "" };
}

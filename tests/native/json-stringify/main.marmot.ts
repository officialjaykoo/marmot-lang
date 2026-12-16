function oneKey(): string { const o = { only: 1 }; return JSON.stringify(o); }
function viaConst(): string { const u = { name: "n", id: 1 }; const list = [u, { name: "m", id: 2 }]; return JSON.stringify(list); }
function changed(): string { const u = { name: "n", id: 1 }; u.id = 2; u.id += 5; return JSON.stringify(u); }
function plain(): string {
  const text = JSON.stringify({ a: 1, b: [1, 2], c: { d: "x" } });
  const back = json.fromStr(text);
  if (back.kind === "err") return "bad";
  return text + " " + json.toString(back.value) + " " + JSON.stringify(back.value) + " " + JSON.stringify(back.value, null, 1);
}
export function main(cli: Cli): Exit {
  return { code: 0, stdout: viaConst() + oneKey() + changed() + plain() + "\n", stderr: "" };
}

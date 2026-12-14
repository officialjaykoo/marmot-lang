// A record wider than 64 fields copied to a worker and back, and stored as a database row:
// both rebuild the record in the runtime, with the heap-field mask past the 64th field.
type Wide = { id: string; f00: int; f01: int; f02: int; f03: string; f04: int; f05: int; f06: int; f07: int; f08: int; f09: int; f10: string; f11: int; f12: int; f13: int; f14: int; f15: int; f16: int; f17: string; f18: int; f19: int; f20: int; f21: int; f22: int; f23: int; f24: string; f25: int; f26: int; f27: int; f28: int; f29: int; f30: int; f31: string; f32: int; f33: int; f34: int; f35: int; f36: int; f37: int; f38: string; f39: int; f40: int; f41: int; f42: int; f43: int; f44: int; f45: string; f46: int; f47: int; f48: int; f49: int; f50: int; f51: int; f52: string; f53: int; f54: int; f55: int; f56: int; f57: int; f58: int; f59: string; f60: int; f61: int; f62: int; f63: int; f64: string; f65: int; f66: string; f67: int; f68: int; f69: string };

const wides: Table<Wide> = table("wides");

function bump(w: Wide): Wide {
  return { ...w, f00: w.f00 + 1, f64: `${w.f64}+`, f69: `${w.f69}!` };
}

function show(w: Wide): string {
  return `${w.id} ${w.f00} ${w.f03} ${w.f64} ${w.f65} ${w.f66} ${w.f69}`;
}

export function main(cli: Cli, workers: Workers, db: Db): Exit {
  const w: Wide = { id: "w1", f00: 0, f01: 3, f02: 6, f03: "s3", f04: 12, f05: 15, f06: 18, f07: 21, f08: 24, f09: 27, f10: "s10", f11: 33, f12: 36, f13: 39, f14: 42, f15: 45, f16: 48, f17: "s17", f18: 54, f19: 57, f20: 60, f21: 63, f22: 66, f23: 69, f24: "s24", f25: 75, f26: 78, f27: 81, f28: 84, f29: 87, f30: 90, f31: "s31", f32: 96, f33: 99, f34: 102, f35: 105, f36: 108, f37: 111, f38: "s38", f39: 117, f40: 120, f41: 123, f42: 126, f43: 129, f44: 132, f45: "s45", f46: 138, f47: 141, f48: 144, f49: 147, f50: 150, f51: 153, f52: "s52", f53: 159, f54: 162, f55: 165, f56: 168, f57: 171, f58: 174, f59: "s59", f60: 180, f61: 183, f62: 186, f63: 189, f64: "s64", f65: 195, f66: "s66", f67: 201, f68: 204, f69: "s69" };
  const k = workers.start(bump);
  workers.postMessage(k, w);
  workers.postMessage(k, { ...w, id: "w2" });
  let out: string[] = [];
  for (const i of range(0, 2)) {
    const r = workers.receive(k);
    out.push(r.kind === "ok" ? show(r.value) : r.error);
  }
  const saved = db.insert(wides, bump(w));
  out.push(saved.kind === "ok" ? show(saved.value) : "insert failed");
  const got = db.get(wides, "w1");
  out.push(got.kind === "some" ? `${show(got.value)} ${equals(got.value, bump(w))}` : "missing");
  out.push(`${db.all(wides).length}`);
  return { code: 0, stdout: `${out.join("\n")}\n`, stderr: "" };
}

export function so(o: Option<string>): string {
  if (o.kind === "some") {
    return o.value;
  }
  return "undefined";
}

export function io(o: Option<int>): string {
  if (o.kind === "some") {
    return `${o.value}`;
  }
  return "undefined";
}

export function j(xs: int[]): string {
  return xs.map((x) => `${x}`).join();
}

// marmot: TS syntax, no async/Promise/npm
// TextEncoder and TextDecoder (UTF-8): same bytes and the same text as Node.

function bytes(xs: number[]): Uint8Array {
  return Uint8Array.from(xs);
}

function show(b: Uint8Array): string {
  return `${b.length}:${b.join(",")}`;
}

function codes(s: string): string {
  const out: string[] = [];
  for (const c of s) {
    out.push((c.codePointAt(0) ?? 0).toString(16));
  }
  return out.join(" ");
}

export function main(cli: Cli): Exit {
  const out: string[] = [];
  const enc = new TextEncoder();
  out.push(show(enc.encode("")));
  out.push(show(enc.encode()));
  out.push(show(enc.encode("abc")));
  out.push(show(enc.encode("héllo wörld ✓ 😀 \u0000 \u{10FFFF} ￿")));

  const dec = new TextDecoder();
  out.push(`[${dec.decode()}]`);
  out.push(`[${dec.decode(bytes([]))}]`);
  out.push(dec.decode(enc.encode("round trip é ✓ 😀")));
  out.push(codes(dec.decode(bytes([0xef, 0xbb, 0xbf, 0x41]))));
  out.push(codes(dec.decode(bytes([0xef, 0xbb, 0xbf]))));
  out.push(codes(dec.decode(bytes([0x41, 0xef, 0xbb, 0xbf, 0x42]))));
  out.push(codes(new TextDecoder("utf-8", { ignoreBOM: true }).decode(bytes([0xef, 0xbb, 0xbf, 0x41]))));
  out.push(codes(new TextDecoder("UTF8").decode(bytes([0x48, 0x69]))));
  // invalid sequences: one U+FFFD per maximal invalid subpart
  const bad: number[][] = [
    [0xff],
    [0x80],
    [0xc0, 0x80],
    [0xc1, 0xbf],
    [0xc2],
    [0xe0, 0x80, 0x80],
    [0xe0, 0xa0],
    [0xe2, 0x82],
    [0xe2, 0x82, 0x41],
    [0xed, 0xa0, 0x80],
    [0xed, 0xbf, 0xbf],
    [0xf0, 0x80, 0x80, 0x80],
    [0xf0, 0x90, 0x80],
    [0xf0, 0x9f, 0x98],
    [0xf4, 0x90, 0x80, 0x80],
    [0xf5, 0x80, 0x80, 0x80],
    [0xf8, 0x88, 0x80, 0x80, 0x80],
    [0x41, 0xe2, 0x82, 0x42, 0xff, 0xfe, 0x43],
    [0xf0, 0x9f, 0x98, 0x80, 0x80],
  ];
  for (const b of bad) {
    out.push(`${b.join(",")} -> ${codes(dec.decode(bytes(b)))}`);
  }
  const wide = Uint8Array.from([0xe2, 0x82, 0xac, 0x41]);
  out.push(codes(dec.decode(wide.slice(1))));
  return { code: 0, stdout: out.join("\n") + "\n", stderr: "" };
}

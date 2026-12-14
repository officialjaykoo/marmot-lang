function line(net: Net, url: string): string {
  const r = net.get(url);
  switch (r.kind) {
    case "ok":
      return `${r.value.status} ${r.value.body}`;
    case "err":
      return r.error;
  }
}

export function main(cli: Cli, net: Net): Exit {
  const base = unwrapOr(cli.args[0], "");
  const urls = [`${base}/ok`, `${base}/missing`, `${base}/moved`, "ftp://example.com/", "not a url", "http://127.0.0.1:1/"];
  return { code: 0, stdout: `${urls.map((u) => line(net, u)).join("\n")}\n`, stderr: "" };
}

// `env: Env` reads environment variables; `proc: Proc` runs another program (no shell).

function greeting(env: Env): string {
  const who = env.get("MARMOT_GOLDEN_WHO") ?? "nobody";
  const missing = env.get("MARMOT_GOLDEN_SURELY_UNSET");
  return `hello ${who} ${missing === undefined ? "unset" : "set"}`;
}

function gitWorks(proc: Proc): string {
  const r = proc.run("git", ["--version"]);
  if (r.kind === "err") {
    return `git ${r.error}`;
  }
  return r.value.code === 0 && r.value.stdout.startsWith("git version") ? "git ok" : "git odd";
}

function missing(proc: Proc): string {
  const r = proc.run("marmot-no-such-program-3f9a", []);
  return r.kind === "err" ? r.error : `ran ${r.value.code}`;
}

function failing(proc: Proc): string {
  const r = proc.run("git", ["no-such-subcommand-3f9a"]);
  return r.kind === "ok" ? `code ${r.value.code === 0 ? "zero" : "nonzero"} ${r.value.stderr.length > 0}` : r.error;
}

export function main(cli: Cli, env: Env, proc: Proc): Exit {
  return { code: 0, stdout: `${greeting(env)}\n${gitWorks(proc)}\n${missing(proc)}\n${failing(proc)}\n`, stderr: "" };
}

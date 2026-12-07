export interface EnginePackageRow {
  readonly engine: string;
  readonly architecture: string;
  readonly version: string;
  readonly url: string;
  readonly sha256: string;
  readonly active: boolean;
}

export interface AdBlockRuleRow {
  readonly domain: string;
  readonly enabled: boolean;
}

export function buildApprovedCatalogJson(input: {
  readonly packages: readonly EnginePackageRow[];
}): string {
  const catalog = [...input.packages]
    .filter((pkg) => pkg.active)
    .sort((a, b) => {
      const eCmp = a.engine.localeCompare(b.engine);
      if (eCmp !== 0) {
        return eCmp;
      }
      const aCmp = a.architecture.localeCompare(b.architecture);
      if (aCmp !== 0) {
        return aCmp;
      }
      return a.version.localeCompare(b.version);
    })
    .map((pkg) => ({
      Engine: pkg.engine,
      Architecture: pkg.architecture,
      Version: pkg.version,
      Url: pkg.url,
      Sha256: pkg.sha256,
    }));
  return JSON.stringify(catalog);
}

export function buildHostsText(input: {
  readonly rules: readonly AdBlockRuleRow[];
}): string {
  const lines = ["# TetherForge AdBlock Hosts Feed"];
  const domains = [...input.rules]
    .filter((r) => r.enabled)
    .map((r) => r.domain.trim().toLowerCase())
    .filter((d) => d.length > 0 && d !== "localhost" && d.includes("."))
    .sort((a, b) => a.localeCompare(b));
  for (const domain of domains) {
    lines.push(`0.0.0.0 ${domain}`);
  }
  return `${lines.join("\n")}\n`;
}

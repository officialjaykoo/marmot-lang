import type { MiddlewareHandler } from "hono";

export interface A2AuthClaims {
  readonly sub: string;
  readonly role: string;
}

const requestClaimsMap = new WeakMap<Request, A2AuthClaims>();

export function getA2Auth(c: { req: { raw: Request } }): A2AuthClaims {
  const claims = requestClaimsMap.get(c.req.raw);
  if (!claims) {
    throw new Error("Auth claims missing from request context");
  }
  return claims;
}

function base64UrlEncode(bytes: Uint8Array): string {
  let binary = "";
  for (const b of bytes) {
    binary += String.fromCharCode(b);
  }
  return btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/g, "");
}

function base64UrlDecode(str: string): Uint8Array {
  const padded = str.replace(/-/g, "+").replace(/_/g, "/") + "===".slice((str.length + 3) % 4);
  const binary = atob(padded);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i += 1) {
    bytes[i] = binary.charCodeAt(i);
  }
  return bytes;
}

async function signHmac(data: string, secret: string): Promise<string> {
  const enc = new TextEncoder();
  const key = await crypto.subtle.importKey(
    "raw",
    enc.encode(secret),
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["sign"],
  );
  const sig = await crypto.subtle.sign("HMAC", key, enc.encode(data));
  return base64UrlEncode(new Uint8Array(sig));
}

export async function createA2Token(
  claims: A2AuthClaims,
  secret = "mmx-dev-secret",
): Promise<string> {
  const enc = new TextEncoder();
  const header = base64UrlEncode(enc.encode(JSON.stringify({ alg: "HS256", typ: "JWT" })));
  const payload = base64UrlEncode(enc.encode(JSON.stringify(claims)));
  const sig = await signHmac(`${header}.${payload}`, secret);
  return `${header}.${payload}.${sig}`;
}

export async function verifyA2Token(token: string, secret: string): Promise<A2AuthClaims | null> {
  const parts = token.split(".");
  if (parts.length !== 3) {
    return null;
  }
  const [header, payload, signature] = parts;
  if (!header || !payload || !signature) {
    return null;
  }
  const expected = await signHmac(`${header}.${payload}`, secret);
  if (signature !== expected) {
    return null;
  }
  try {
    const decoded = new TextDecoder().decode(base64UrlDecode(payload));
    const parsed: unknown = JSON.parse(decoded);
    if (
      typeof parsed !== "object" ||
      parsed === null ||
      !("sub" in parsed) ||
      !("role" in parsed) ||
      typeof parsed.sub !== "string" ||
      typeof parsed.role !== "string"
    ) {
      return null;
    }
    return { sub: parsed.sub, role: parsed.role };
  } catch {
    return null;
  }
}

export function a2AuthMiddleware(
  allowedRoles: readonly string[],
  secret = "mmx-dev-secret",
): MiddlewareHandler {
  return async (c, next) => {
    const authHeader = c.req.header("authorization") ?? c.req.header("Authorization");
    if (!authHeader || !authHeader.startsWith("Bearer ")) {
      return c.json({ error: { code: "UNAUTHORIZED", message: "Missing Bearer token" } }, 401);
    }
    const claims = await verifyA2Token(authHeader.slice("Bearer ".length).trim(), secret);
    if (!claims) {
      return c.json({ error: { code: "UNAUTHORIZED", message: "Invalid auth token" } }, 401);
    }
    if (allowedRoles.length > 0 && !allowedRoles.includes(claims.role)) {
      return c.json({ error: { code: "FORBIDDEN", message: "Insufficient role" } }, 403);
    }
    requestClaimsMap.set(c.req.raw, claims);
    await next();
    return;
  };
}

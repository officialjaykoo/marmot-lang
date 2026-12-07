import { createHmac, timingSafeEqual } from "node:crypto";

export function verifyWebhookSignature(args: {
  timestamp: string;
  event_id: string;
  order_id: string;
  action: string;
  signature: string;
  secret: string;
}): boolean {
  const payload = `${args.timestamp}:${args.event_id}:${args.order_id}:${args.action}`;
  const expected = createHmac("sha256", args.secret).update(payload).digest("hex");
  const a = Buffer.from(args.signature, "utf8");
  const b = Buffer.from(expected, "utf8");
  if (a.length !== b.length) {
    return false;
  }
  return timingSafeEqual(a, b);
}

export function isTimestampFresh(args: {
  timestamp_sec: string;
  max_age_sec: number;
}): boolean {
  const parsed = Number.parseInt(args.timestamp_sec, 10);
  if (Number.isNaN(parsed)) {
    return false;
  }
  const nowSec = Math.floor(Date.now() / 1000);
  return Math.abs(nowSec - parsed) <= args.max_age_sec;
}

export function resolvePaymentStatus(args: { action: string }): "PAID" | "FAILED" {
  if (args.action === "force_fail") {
    throw new Error("Simulated transient webhook processing failure");
  }
  return args.action === "payment.failed" ? "FAILED" : "PAID";
}

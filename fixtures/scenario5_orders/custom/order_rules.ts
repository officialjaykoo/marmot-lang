export function canTransitionOrder(args: {
  current_status: string;
  next_status: string;
}): boolean {
  if (args.current_status === "PENDING") {
    return args.next_status === "PAID" || args.next_status === "CANCELLED";
  }
  if (args.current_status === "PAID") {
    return args.next_status === "SHIPPED" || args.next_status === "CANCELLED";
  }
  return false;
}

export function extractNextCursor(args: {
  rows: readonly { created_at: string }[];
}): string | null {
  const last = args.rows[args.rows.length - 1];
  return last ? last.created_at : null;
}

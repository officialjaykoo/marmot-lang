import { assertDecimalEqual, assertEqual, expectErr, expectOk } from "../../harness/assert.ts";
import type { TaskCases, TaskInstance } from "../../harness/types.ts";

type Line = { sku: string; qty: number; unit_price: string };

async function total(t: TaskInstance, lines: Line[], coupon: string | null) {
  const out = expectOk(await t.callFn("invoice_total", { lines, coupon })) as Record<
    string,
    unknown
  >;
  return out;
}

const tasks: TaskCases = {
  taskId: "t1_invoice_total",
  cases: [
    {
      name: "invoice_total sums qty * unit_price without a coupon",
      async run(t) {
        const out = await total(
          t,
          [
            { sku: "a", qty: 2, unit_price: "12.50" },
            { sku: "b", qty: 1, unit_price: "4.00" },
          ],
          null,
        );
        assertDecimalEqual(out.subtotal, "29", "subtotal");
        assertDecimalEqual(out.discount, "0", "discount");
        assertDecimalEqual(out.total, "29", "total");
        assertEqual(out.item_count, 3, "item_count");
      },
    },
    {
      name: "invoice_total is exact for 3 x 0.10 (no floating point error)",
      async run(t) {
        const out = await total(t, [{ sku: "a", qty: 3, unit_price: "0.10" }], null);
        assertDecimalEqual(out.subtotal, "0.30", "subtotal");
        assertDecimalEqual(out.total, "0.30", "total");
      },
    },
    {
      name: "invoice_total is exact for 0.1 + 0.2 across lines",
      async run(t) {
        const out = await total(
          t,
          [
            { sku: "a", qty: 1, unit_price: "0.10" },
            { sku: "b", qty: 1, unit_price: "0.20" },
          ],
          null,
        );
        assertDecimalEqual(out.subtotal, "0.30", "subtotal");
      },
    },
    {
      name: "invoice_total SAVE10 takes exactly 10% with no rounding",
      async run(t) {
        const out = await total(t, [{ sku: "a", qty: 3, unit_price: "33.33" }], "SAVE10");
        assertDecimalEqual(out.subtotal, "99.99", "subtotal");
        assertDecimalEqual(out.discount, "9.999", "discount");
        assertDecimalEqual(out.total, "89.991", "total");
        assertEqual(out.item_count, 3, "item_count");
      },
    },
    {
      name: "invoice_total FLAT5 takes 5.00 off a larger subtotal",
      async run(t) {
        const out = await total(t, [{ sku: "a", qty: 2, unit_price: "7.25" }], "FLAT5");
        assertDecimalEqual(out.subtotal, "14.50", "subtotal");
        assertDecimalEqual(out.discount, "5", "discount");
        assertDecimalEqual(out.total, "9.50", "total");
      },
    },
    {
      name: "invoice_total FLAT5 never discounts more than the subtotal",
      async run(t) {
        const out = await total(t, [{ sku: "a", qty: 3, unit_price: "0.10" }], "FLAT5");
        assertDecimalEqual(out.subtotal, "0.30", "subtotal");
        assertDecimalEqual(out.discount, "0.30", "discount");
        assertDecimalEqual(out.total, "0", "total");
      },
    },
    {
      name: "invoice_total accepts a zero unit price",
      async run(t) {
        const out = await total(
          t,
          [
            { sku: "free", qty: 4, unit_price: "0.00" },
            { sku: "b", qty: 1, unit_price: "1.05" },
          ],
          null,
        );
        assertDecimalEqual(out.subtotal, "1.05", "subtotal");
        assertEqual(out.item_count, 5, "item_count");
      },
    },
    {
      name: "invoice_total rejects no lines with EMPTY_INVOICE",
      async run(t) {
        expectErr(await t.callFn("invoice_total", { lines: [], coupon: null }), "EMPTY_INVOICE");
      },
    },
    {
      name: "invoice_total rejects qty 0 with INVALID_QUANTITY",
      async run(t) {
        expectErr(
          await t.callFn("invoice_total", {
            lines: [
              { sku: "a", qty: 1, unit_price: "1.00" },
              { sku: "b", qty: 0, unit_price: "1.00" },
            ],
            coupon: null,
          }),
          "INVALID_QUANTITY",
        );
      },
    },
    {
      name: "invoice_total rejects a negative qty with INVALID_QUANTITY",
      async run(t) {
        expectErr(
          await t.callFn("invoice_total", {
            lines: [{ sku: "a", qty: -2, unit_price: "1.00" }],
            coupon: null,
          }),
          "INVALID_QUANTITY",
        );
      },
    },
    {
      name: "invoice_total rejects a repeated sku with DUPLICATE_SKU",
      async run(t) {
        expectErr(
          await t.callFn("invoice_total", {
            lines: [
              { sku: "a", qty: 1, unit_price: "1.00" },
              { sku: "a", qty: 2, unit_price: "2.00" },
            ],
            coupon: null,
          }),
          "DUPLICATE_SKU",
        );
      },
    },
    {
      name: "invoice_total rejects an unknown coupon with UNKNOWN_COUPON",
      async run(t) {
        expectErr(
          await t.callFn("invoice_total", {
            lines: [{ sku: "a", qty: 1, unit_price: "1.00" }],
            coupon: "save10",
          }),
          "UNKNOWN_COUPON",
        );
      },
    },
    {
      name: "invoice_total reports INVALID_QUANTITY before DUPLICATE_SKU and UNKNOWN_COUPON",
      async run(t) {
        expectErr(
          await t.callFn("invoice_total", {
            lines: [
              { sku: "a", qty: 0, unit_price: "1.00" },
              { sku: "a", qty: 1, unit_price: "1.00" },
            ],
            coupon: "BOGUS",
          }),
          "INVALID_QUANTITY",
        );
        expectErr(
          await t.callFn("invoice_total", {
            lines: [
              { sku: "a", qty: 1, unit_price: "1.00" },
              { sku: "a", qty: 1, unit_price: "1.00" },
            ],
            coupon: "BOGUS",
          }),
          "DUPLICATE_SKU",
        );
      },
    },
  ],
};

export default tasks;

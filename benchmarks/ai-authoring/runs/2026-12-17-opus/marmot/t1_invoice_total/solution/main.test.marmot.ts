// marmot: TS syntax, no async/Promise/npm
// Tests are literal input and expected output: no computing the expected value with the code under test.
import { invoice_total } from "./main.marmot.ts";

function testNoCoupon(): Check[] {
  const r = invoice_total([{ sku: "A", qty: 2, unit_price: dec.lit("12.50") }, { sku: "B", qty: 1, unit_price: dec.lit("3.25") }], null);
  if (r.kind === "ok") {
    return [
      assertEqual(dec.toString(r.value.subtotal), "28.25"),
      assertEqual(dec.toString(r.value.discount), "0"),
      assertEqual(dec.toString(r.value.total), "28.25"),
      assertEqual(r.value.item_count, 3),
    ];
  }
  return [assertEqual(r.kind, "ok")];
}

function testSave10(): Check[] {
  const r = invoice_total([{ sku: "A", qty: 3, unit_price: dec.lit("0.33") }], "SAVE10");
  if (r.kind === "ok") {
    return [
      assertEqual(dec.cmp(r.value.discount, dec.lit("0.099")), 0),
      assertEqual(dec.cmp(r.value.total, dec.lit("0.891")), 0),
    ];
  }
  return [assertEqual(r.kind, "ok")];
}

function testFlat5Capped(): Check[] {
  const r = invoice_total([{ sku: "A", qty: 1, unit_price: dec.lit("3.00") }], "FLAT5");
  if (r.kind === "ok") {
    return [
      assertEqual(dec.cmp(r.value.discount, dec.lit("3")), 0),
      assertEqual(dec.cmp(r.value.total, dec.lit("0")), 0),
    ];
  }
  return [assertEqual(r.kind, "ok")];
}

function testErrors(): Check[] {
  return [
    assertEqual(invoice_total([], null), err("EMPTY_INVOICE")),
    assertEqual(invoice_total([{ sku: "A", qty: 0, unit_price: dec.lit("1") }], "BOGUS"), err("INVALID_QUANTITY")),
    assertEqual(invoice_total([{ sku: "A", qty: 1, unit_price: dec.lit("1") }, { sku: "A", qty: 1, unit_price: dec.lit("1") }], "BOGUS"), err("DUPLICATE_SKU")),
    assertEqual(invoice_total([{ sku: "A", qty: 1, unit_price: dec.lit("1") }], "BOGUS"), err("UNKNOWN_COUPON")),
  ];
}

// marmot: TS syntax, no async/Promise/npm
// Tests are literal input and expected output: no computing the expected value with the code under test.
import { invoice_total } from "./main.marmot.ts";

function testEmpty(): Check[] {
  return [assertEqual(invoice_total([], null), err("EMPTY_INVOICE"))];
}

function testInvalidQuantity(): Check[] {
  return [
    assertEqual(invoice_total([{ sku: "A", qty: 0, unit_price: dec.lit("1.00") }], null), err("INVALID_QUANTITY")),
    assertEqual(invoice_total([{ sku: "A", qty: -2, unit_price: dec.lit("1.00") }], "BOGUS"), err("INVALID_QUANTITY")),
  ];
}

function testDuplicateSku(): Check[] {
  return [
    assertEqual(
      invoice_total([{ sku: "A", qty: 1, unit_price: dec.lit("1.00") }, { sku: "A", qty: 2, unit_price: dec.lit("2.00") }], "BOGUS"),
      err("DUPLICATE_SKU"),
    ),
  ];
}

function testUnknownCoupon(): Check[] {
  return [assertEqual(invoice_total([{ sku: "A", qty: 1, unit_price: dec.lit("1.00") }], "save10"), err("UNKNOWN_COUPON"))];
}

function testNoCoupon(): Check[] {
  const r = invoice_total([{ sku: "A", qty: 2, unit_price: dec.lit("12.50") }, { sku: "B", qty: 1, unit_price: dec.lit("0.99") }], null);
  if (r.kind !== "ok") {
    return [assertTrue(false)];
  }
  return [
    assertEqual(dec.cmp(r.value.subtotal, dec.lit("25.99")), 0),
    assertEqual(dec.cmp(r.value.discount, dec.lit("0")), 0),
    assertEqual(dec.cmp(r.value.total, dec.lit("25.99")), 0),
    assertEqual(r.value.item_count, 3),
  ];
}

function testSave10(): Check[] {
  const r = invoice_total([{ sku: "A", qty: 1, unit_price: dec.lit("0.99") }], "SAVE10");
  if (r.kind !== "ok") {
    return [assertTrue(false)];
  }
  return [
    assertEqual(dec.cmp(r.value.discount, dec.lit("0.099")), 0),
    assertEqual(dec.cmp(r.value.total, dec.lit("0.891")), 0),
  ];
}

function testFlat5(): Check[] {
  const big = invoice_total([{ sku: "A", qty: 1, unit_price: dec.lit("20.00") }], "FLAT5");
  const small = invoice_total([{ sku: "A", qty: 3, unit_price: dec.lit("1.10") }], "FLAT5");
  if (big.kind !== "ok" || small.kind !== "ok") {
    return [assertTrue(false)];
  }
  return [
    assertEqual(dec.cmp(big.value.discount, dec.lit("5")), 0),
    assertEqual(dec.cmp(big.value.total, dec.lit("15")), 0),
    assertEqual(dec.cmp(small.value.discount, dec.lit("3.30")), 0),
    assertEqual(dec.cmp(small.value.total, dec.lit("0")), 0),
  ];
}

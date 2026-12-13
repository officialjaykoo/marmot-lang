import { add } from "./math.mmx.ts";
function testAdd(): Check[] {
  return [assertEqual(add(1, 2), 3)];
}
function testWrong(): Check[] {
  return [assertEqual(add(1, 2), 3), assertEqual(add(2, 2), 5)];
}
function testStop(): Check[] {
  return [assertEqual(add(9223372036854775807, 1), 0)];
}

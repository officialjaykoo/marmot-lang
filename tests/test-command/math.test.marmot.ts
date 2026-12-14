import { add } from "./math.marmot.ts";
function testAdd(): Check[] {
  return [assertEqual(add(1, 2), 3)];
}
function testWrong(): Check[] {
  return [assertEqual(add(1, 2), 3), assertEqual(add(2, 2), 5)];
}
function testStop(): Check[] {
  return [assertEqual(add(9007199254740992, 1), 0)];
}

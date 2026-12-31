import { expect, test } from "nsh/test";
import { cardAfter } from "./asks";

test("one press leads to the oldest card, the next to the one after it, and then around", () => {
  const order = ["first", "second", "third"];
  const visit = (last: string | undefined, whole: string[] = []) => cardAfter(last, order, (id) => whole.includes(id));
  expect(visit(undefined)).toBe("first");
  expect(visit("first", ["first"])).toBe("second");
  expect(visit("first", ["first", "second"])).toBe("third");
  expect(visit("third", ["third"])).toBe("first");
  expect(visit("answered")).toBe("first");
  expect(visit("first", order)).toBe(undefined);
});

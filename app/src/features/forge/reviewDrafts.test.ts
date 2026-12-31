import { expect, test } from "nsh/test";
import { withReturned } from "./reviewDrafts";

test("a comment that was not posted comes back in front of what was written since", () => {
  expect(withReturned("First note", "")).toBe("First note");
  expect(withReturned("First note", null)).toBe("First note");
  expect(withReturned("First note", " \n")).toBe("First note");
  expect(withReturned("First note", "Second note")).toBe("First note\n\nSecond note");
});

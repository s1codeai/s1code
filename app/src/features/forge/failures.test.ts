import { expect, test } from "nsh/test";
import { pausedUntil } from "./failures";

test("a pause that ends after midnight still reads as a time, and only a longer one names its day", () => {
  const night = new Date(2026, 11, 31, 23, 59).getTime();
  expect(pausedUntil(night + 6 * 60_000, "github.com", night)).toBe("Paused until 00:05 · github.com");
  expect(pausedUntil(night + 30 * 3_600_000, "github.com", night)).toContain("Jan 2, 2027");
});

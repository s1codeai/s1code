import { expect, test } from "nsh/test";
import { readTime, repeatOf, repeatOptions, scheduleFor, type Repeat } from "./routine";

test("a picked repeat reads back as the same choice", () => {
  const picks: Exclude<Repeat, "custom">[] = ["daily", "workdays", "day:3", "every:30"];
  for (const pick of picks) expect(repeatOf(scheduleFor(pick, "08:15"))).toBe(pick);
  expect(scheduleFor("day:3", "08:15")).toEqual({ time: "08:15", weekdays: [3] });
  expect(scheduleFor("daily", undefined).time).toBe("09:00");
});

test("a repeat outside the list stays as it is until another one is picked", () => {
  const schedule = { time: "10:00", weekdays: [1, 3] };
  expect(repeatOf(schedule)).toBe("custom");
  expect(repeatOptions(schedule)[0]?.value).toBe("custom");
  expect(repeatOptions(scheduleFor("daily", "10:00")).some((option) => option.value === "custom")).toBe(false);
});

test("a time can be typed the short way", () => {
  expect(readTime("9:05")).toBe("09:05");
  expect(readTime("930")).toBe("09:30");
  expect(readTime("18")).toBe("18:00");
  expect(readTime("24:00")).toBeUndefined();
  expect(readTime("9:75")).toBeUndefined();
  expect(readTime("soon")).toBeUndefined();
});

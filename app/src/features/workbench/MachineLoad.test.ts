import { expect, test } from "nsh/test";
import type { HostLoadView } from "../../store/types";
import { awaitedParts, readings, strainedReading } from "./MachineLoad";

const GIB = 1024 ** 3;
const load = (over: Partial<HostLoadView> = {}): HostLoadView => ({
  cpu: { percent: 34, level: "none" },
  memory: { freeBytes: 12 * GIB, totalBytes: 32 * GIB, level: "none" },
  disk: { freeBytes: 182e9, totalBytes: 494e9, level: "none" },
  ...over,
});

test("a machine lists only the parts it can read", () => {
  expect(readings(load()).map((reading) => [reading.part, reading.value])).toEqual([["cpu", "34%"], ["memory", "20 / 32 GB"], ["disk", "182 GB free"]]);
  expect(readings(load({ cpu: undefined, memory: undefined })).map((reading) => reading.part)).toEqual(["disk"]);
});

test("a Windows computer waits only for the part it can report", () => {
  expect(awaitedParts(true, "windows")).toEqual(["disk"]);
  expect(awaitedParts(false, "windows")).toEqual(["cpu", "memory", "disk"]);
  expect(awaitedParts(true, "macos")).toEqual(["cpu", "memory", "disk"]);
});

test("a folded machine names its worst part and stays silent while calm", () => {
  const memory = { freeBytes: 4 * GIB, totalBytes: 32 * GIB, level: "elevated" as const };
  const disk = { freeBytes: 6.2e9, totalBytes: 494e9, level: "severe" as const };
  expect(strainedReading(readings(load()))).toBeUndefined();
  expect(strainedReading(readings(load({ memory })))?.brief).toBe("Memory 88%");
  expect(strainedReading(readings(load({ memory, disk })))?.brief).toBe("6.2 GB left");
});

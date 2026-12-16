import { expect, test } from "nsh/test";
import { flag, latestWrite, persisted, restorePersisted, writeStored } from "./persisted";

test("an unknown flag is not an explicit opt out", () => {
  expect(flag.parse("0")).toBe(false);
  expect(flag.parse("1")).toBe(true);
  expect(flag.parse("unexpected")).toBe(undefined);
});

test("a stored value is restored", async () => {
  await writeStored("persisted-test-restored", "1");
  const value = persisted("persisted-test-restored", false, flag);
  await restorePersisted();
  expect(value()).toBe(true);
});

test("a value set while the restore is reading storage is kept", async () => {
  await writeStored("persisted-test-raced", "1");
  const value = persisted("persisted-test-raced", false, flag);
  const restoring = restorePersisted();
  value.set(false);
  await restoring;
  expect(value()).toBe(false);
});

test("saving a burst keeps the latest snapshot behind the active write and still saves after an error", async () => {
  let start!: () => void;
  let finish!: () => void;
  const started = new Promise<void>((resolve) => { start = resolve; });
  const gate = new Promise<void>((resolve) => { finish = resolve; });
  const saved: number[] = [];
  const failures: unknown[] = [];
  const save = latestWrite((error) => failures.push(error));
  const first = save(async () => {
    start();
    await gate;
    saved.push(1);
  });
  await started;
  for (let value = 2; value <= 100; value++) void save(async () => { saved.push(value); });
  expect(saved).toEqual([]);
  finish();
  await first;
  expect(saved).toEqual([1, 100]);
  const fault = new Error("could not write");
  await save(async () => { throw fault; });
  expect(failures).toEqual([fault]);
  await save(async () => { saved.push(101); });
  expect(saved).toEqual([1, 100, 101]);
});

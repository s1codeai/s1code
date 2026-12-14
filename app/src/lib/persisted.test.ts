import { expect, test } from "nsh/test";
import { flag, persisted, restorePersisted, writeStored } from "./persisted";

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

import { expect, test } from "nsh/test";
import { completeOnboarding, prefs, prefsHydration, restorePrefs } from "../features/settings/prefs";
import { readStored, writeStored } from "../lib/persisted";
import { readImportSelection, restoreImportPaths, saveImportSelection } from "./welcomeSelection";

test("Welcome restores saved checks in scan order and selects newly discovered paths unless opted out", () => {
  const knownKeys = Array.from({ length: 5000 }, (_, i) => `/project/${i}`);
  const fresh = ["/new", ...knownKeys.slice(1)];
  const saved = { knownKeys, keys: ["/project/4999", "/project/0", "/project/1"], optedOut: false };
  expect([...restoreImportPaths(fresh, saved)]).toEqual(["/new", "/project/1", "/project/4999"]);
  expect([...restoreImportPaths(fresh, { ...saved, optedOut: true })]).toEqual([]);
  expect([...restoreImportPaths(["/new", "/old"], null)]).toEqual(["/new", "/old"]);
});

test("restoring older preferences leaves onboarding open and completion survives a reload", async () => {
  await writeStored("prefs", JSON.stringify({ timeFormat: "24h", notifyDone: true }));
  await restorePrefs();
  expect(prefs().onboarding_completed_at).toBe(null);
  await completeOnboarding();
  expect(prefsHydration()).toBe("ready");
  const stored = JSON.parse((await readStored("prefs"))!);
  expect(stored.timeFormat).toBe("24h");
  expect(stored.notifyDone).toBe(true);
  expect(typeof stored.onboarding_completed_at).toBe("string");
});

test("Welcome project choices belong to each environment", async () => {
  const selected = { knownKeys: ["/one", "/two"], keys: ["/one"], optedOut: false };
  await saveImportSelection("first", selected);
  await saveImportSelection("second", null);
  expect(await readImportSelection("first")).toEqual(selected);
  expect(await readImportSelection("second")).toBe(null);
});

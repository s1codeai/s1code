import { expect, test } from "nsh/test";
import { completeOnboarding, prefs, prefsHydration, restorePrefs } from "../features/settings/prefs";
import { readStored, writeStored } from "../lib/persisted";
import { readImportSelection, restoreImportPaths, saveImportSelection, suggestedImports } from "./welcomeSelection";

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

test("only recent active repositories are preselected, a person's choices also apply to existing projects", () => {
  const ordinary = { git: { remoteKey: "origin", repository: "demo" }, alreadyImported: false, threadCount: 3, lastActiveAt: 1_000 };
  const now = 1_000 + 30 * 24 * 60 * 60 * 1_000;
  const candidates = [
    { ...ordinary, path: "/active" },
    { ...ordinary, path: "/future", lastActiveAt: now + 1 },
    { ...ordinary, path: "/older", lastActiveAt: 999 },
    { ...ordinary, path: "/single", threadCount: 1 },
    { ...ordinary, path: "/existing", alreadyImported: true },
    { ...ordinary, path: "/folder", git: undefined },
  ];
  const paths = candidates.map(({ path }) => path);
  const suggested = suggestedImports(candidates, now);
  expect([...restoreImportPaths(paths, null, suggested)]).toEqual(["/active"]);
  const saved = { knownKeys: ["/active", "/existing"], keys: ["/existing"], optedOut: false };
  expect([...restoreImportPaths(paths, saved, suggested)]).toEqual(["/existing"]);
  expect([...restoreImportPaths(paths, { ...saved, optedOut: true }, suggested)]).toEqual([]);
});

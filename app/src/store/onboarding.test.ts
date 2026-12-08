import { expect, test } from "nsh/test";
import { completeOnboarding, firstRunDecision, prefs, restorePrefs } from "../features/settings/prefs";
import { readStored, writeStored } from "../lib/persisted";
import { agentSessionImport, agentSessionScan, providerAuthState, providerInstallState, providerSetupTerminal, readImportSelection, saveImportSelection } from "./onboarding";

test("restoring older preferences leaves onboarding open and completion survives a reload", async () => {
  await writeStored("prefs", JSON.stringify({ timeFormat: "24h", notifyDone: true }));
  await restorePrefs();
  expect(prefs().onboarding_completed_at).toBe(null);
  await completeOnboarding();
  expect(firstRunDecision().decision).toBe("app");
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

test("Welcome setup and history calls stay scoped to the chosen environment", async () => {
  const missing = "missing-welcome-environment";
  const results = await Promise.all([
    providerAuthState(missing, "claude"),
    providerInstallState(missing, "codex"),
    providerSetupTerminal(missing, "agy", "terminalSignIn"),
    agentSessionScan(missing),
    agentSessionImport(missing, "project", "/workspace"),
  ]);
  expect(results.map((result) => result.error)).toEqual(Array(5).fill("unknownEnvironment"));
});

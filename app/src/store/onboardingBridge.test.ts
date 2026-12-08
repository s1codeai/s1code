import { expect, test } from "nsh/test";
import { agentSessionImport, agentSessionScan, providerAuthState, providerInstallState, providerSetupTerminal } from "./onboarding";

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

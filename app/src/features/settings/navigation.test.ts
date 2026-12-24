import { expect, test } from "nsh/test";
import { setSettingsOpen, settingsSubpage } from "../../shared/dialogs";
import { closeSettings, openSetting } from "./navigation";

test("closing settings keeps the open agent but not the step it was opened for", () => {
  openSetting("agents", undefined, undefined, { kind: "agent", id: "codex", action: "signIn" });
  setSettingsOpen(true);
  closeSettings();
  expect(settingsSubpage()).toEqual({ kind: "agent", id: "codex" });
});

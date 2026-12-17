import { keymap } from "nsh";
import "./App";
import { quitApp, quitCompletely } from "./src/features/shell/lifecycle";

keymap.bind("mod+shift+1", quitApp, { when: "always" });
keymap.bind("mod+shift+2", () => void quitCompletely(), { when: "always" });

import { batch, computed, signal } from "nsh";
import { watch } from "../../lib/reactive";
import { setDrawerOpen, setSettingsOpen } from "../../shared/dialogs";
import { persist } from "../../shared/feedback";
import { completeOnboarding, firstRunDecision } from "../../store/onboarding";
import { LOCAL } from "../../store/session";
import { setSettingsTarget } from "../environments/target";
import { closeSettings, openSetting } from "../settings/navigation";

export type Visit = { from: "first" | "about" | "projects"; envId: string };

const active = signal<Visit | null>(null);
export const welcomeVisit = () => active();
const pending = signal(true);
export const checkingFirstRun = () => pending() && !active();
export const enterWorkspace = () => pending.set(false);
export const welcomeVisible = () => pending() || active() !== null;
export const finishingWelcome = signal(false);

export function openWelcome(from: "about" | "projects", envId: string) {
  batch(() => {
    enterWorkspace();
    closeSettings();
    setDrawerOpen(false);
    active.set({ from, envId });
  });
}

export function leaveWelcome(visit: Visit, back: boolean) {
  if (active() !== visit) return;
  batch(() => {
    active.set(null);
    if (back && visit.from !== "first") {
      setSettingsTarget(visit.envId);
      openSetting(visit.from);
      setSettingsOpen(true);
    }
  });
}

export function finishComputerSetup() {
  const visit = welcomeVisit();
  if (visit?.from !== "first" || finishingWelcome()) return;
  leaveWelcome(visit, false);
  persist(completeOnboarding());
}

export function trackFirstRun() {
  let recorded = false;
  watch(computed(firstRunDecision), ({ decision, persistCompletion }) => {
    if (active() || decision === "pending") return;
    if (decision === "wizard" && pending()) active.set({ from: "first", envId: LOCAL });
    enterWorkspace();
    if (persistCompletion && !recorded) {
      recorded = true;
      persist(completeOnboarding());
    }
  });
}

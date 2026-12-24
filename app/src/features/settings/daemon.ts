import { computed, signal } from "nsh";
import { daemonInfo, restartDaemon } from "../../store/settings";
import { isLive, localOnline, onLocalConnectionChanged } from "../../store/session";
import type { ActionResult, DaemonInfoView } from "../../store/types";
import { persist } from "../../shared/feedback";
import { latest, watch } from "../../lib/reactive";
import { logProblem } from "../../lib/problems";
import { later } from "../../lib/timers";

const RESTART_LIMIT = 30_000;

const info = signal<DaemonInfoView | null>(null);
const restarting = signal(false);

export const currentDaemonInfo = () => info();
export const restartingDaemon = () => restarting();

export function watchDaemonInfo() {
  const newest = latest();
  watch(computed(() => isLive() && localOnline()), (online) => {
    const current = newest();
    info.set(null);
    if (!online) return;
    void daemonInfo().then((next) => {
      if (current()) info.set(next);
    }).catch((error: unknown) => logProblem("Could not read local daemon information", error));
  });
}

export function duringRestart(pending: Promise<ActionResult>): Promise<ActionResult> {
  restarting.set(true);
  let dropped = false;
  const stop = onLocalConnectionChanged((connection) => {
    if (connection !== "online") dropped = true;
    else if (dropped) finish();
  });
  const cancel = later(RESTART_LIMIT, finish);
  function finish() {
    cancel();
    stop();
    restarting.set(false);
  }
  pending.then((result) => {
    if (!result.ok) finish();
  }, finish);
  return pending;
}

export const restartLocalDaemon = () => void persist(duringRestart(restartDaemon()));

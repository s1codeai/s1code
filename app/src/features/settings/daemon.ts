import { signal } from "nsh";
import { daemonInfo, restartDaemon } from "../../store/settings";
import { isLive, onLocalConnectionChanged } from "../../store/session";
import type { DaemonInfoView } from "../../store/types";
import { persist } from "../../shared/feedback";
import { latest } from "../../lib/reactive";

const info = signal<DaemonInfoView | null>(null);
const restarting = signal(false);

export const currentDaemonInfo = () => info();
export const restartingDaemon = () => restarting();

const newest = latest();

export function loadDaemonInfo() {
  if (!isLive()) return;
  const current = newest();
  void daemonInfo().then((next) => {
    if (current() && next) info.set(next);
  });
}

export function restartLocalDaemon() {
  restarting.set(true);
  let dropped = false;
  const stop = onLocalConnectionChanged((connection) => {
    if (connection !== "online") dropped = true;
    else if (dropped) finish();
  });
  function finish() {
    stop();
    restarting.set(false);
    loadDaemonInfo();
  }
  const pending = restartDaemon();
  pending.then((result) => {
    if (!result.ok) finish();
  }, finish);
  persist(pending);
}

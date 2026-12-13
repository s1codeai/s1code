import { cleanup, lifecycle } from "nsh";
import { inputAge, noteInput } from "../../lib/input";
import { watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { windowFocused } from "../../lib/windowFocus";
import { onThreadsChanged } from "../../store/session";

const idle = 360_000;
const lastRead = new Map<string, number>();

export function useForgeLiveRefresh(key: string, enabled: () => boolean, ready: () => boolean, refresh: () => void) {
  const timer = pending();
  let turnPending = false;
  const visible = () => enabled() && lifecycle() !== "background" && windowFocused();
  const read = (afterTurn = false) => {
    if (!visible() || (!afterTurn && Date.now() - (lastRead.get(key) ?? 0) < 10_000)) return;
    if (!ready()) {
      turnPending ||= afterTurn;
      return;
    }
    turnPending = false;
    lastRead.set(key, Date.now());
    refresh();
  };
  const interacted = () => {
    const wasIdle = inputAge() >= idle;
    noteInput();
    if (wasIdle) read();
  };
  if (!lastRead.has(key)) lastRead.set(key, Date.now());
  watch(visible, (active) => {
    if (!active) return;
    if (inputAge() < idle) read();
    timer.every(300_000, () => { if (inputAge() < idle) read(); });
    return timer.cancel;
  });
  watch(ready, (available) => { if (available && turnPending) read(true); });
  cleanup(onThreadsChanged((before, after) => {
    const running = new Set(before.filter((thread) => thread.busy).map((thread) => JSON.stringify([thread.envId, thread.threadId])));
    if (after.some((thread) => !thread.busy && (thread.status === "completed" || thread.status === "failed")
      && running.has(JSON.stringify([thread.envId, thread.threadId])))) read(true);
  }));
  return { interacted, read: () => lastRead.set(key, Date.now()) };
}

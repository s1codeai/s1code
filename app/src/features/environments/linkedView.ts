import { computed, signal } from "nsh";
import { t } from "nsh/i18n";
import { task, watch } from "../../lib/reactive";
import { followMovedDrafts } from "../../shared/drafts";
import { failureText } from "../../shared/failures";
import { cancelPairing, confirmPairing, pairThroughPeer } from "../../store/environments";
import { currentThread, openThread } from "../../store/selection";
import { allThreads, catalogReady, environmentOf, environments, hostKey, isOnline, LOCAL, threadKey } from "../../store/session";
import type { PeerLinkView, ThreadView } from "../../store/types";
import { defaultDeviceName, pairRequest } from "./actions";

export type LinkedTarget = { source: string; envId: string; threadId: string; follow?: boolean };
export const linkedTarget = signal<LinkedTarget | null>(null);

export function previewLinkedThread(source: string, target: string, threadId: string, follow = false) {
  const envId = hostKey(target);
  if (envId === LOCAL || source === envId || isOnline(envId)) return false;
  linkedTarget.set({ source, envId, threadId, follow });
  return true;
}

export function openMovedThread(thread: ThreadView, automatic = false) {
  const move = thread.handoff;
  if (move?.phase !== "moved" || !move.threadId) return;
  const destination = hostKey(move.environmentId);
  if (automatic && environmentOf(destination)?.enabled === false) return;
  if (!previewLinkedThread(thread.envId, destination, move.threadId, automatic)) {
    openThread(move.threadId, destination);
  }
}

export function trackMoves() {
  watch(() => catalogReady() && [allThreads(), environments()], ready => {
    if (ready) followMovedDrafts();
  });
  const key = computed(() => {
    const thread = currentThread();
    return catalogReady() && thread?.handoff?.phase === "moved" ? threadKey(thread) : undefined;
  });
  watch(key, selected => {
    const thread = currentThread();
    if (selected && thread) openMovedThread(thread, true);
  });
}

const attempted = new Set<string>();

export function useLinkedConnection(target: () => LinkedTarget, link: () => PeerLinkView | undefined) {
  const problem = signal<string | null>(null);
  const finish = (value: LinkedTarget) => {
    if (linkedTarget() !== value || !isOnline(value.envId)) return;
    linkedTarget.set(null);
    openThread(value.threadId, value.envId);
  };
  watch(computed(() => isOnline(target().envId)), online => {
    if (online) finish(target());
  });
  const connect = task(async (manual: boolean) => {
    const selected = target();
    const current = link();
    if (environmentOf(selected.envId)) return;
    if (manual || !current?.canPair) {
      pairRequest.set({ expected: selected.envId, address: current?.urls[0] });
      return;
    }
    problem.set(null);
    const name = defaultDeviceName();
    const preview = await pairThroughPeer(selected.source, selected.envId, name);
    const attempt = preview.attemptId;
    if (!attempt || preview.code) {
      problem.set(preview.code ? failureText(preview.code) : t("move.noAccess"));
      return;
    }
    try {
      if (linkedTarget() !== selected || environmentOf(selected.envId)) return;
      const result = await confirmPairing(attempt, name);
      if (result.ok) finish(selected);
      else problem.set(failureText(result.code));
    } finally {
      cancelPairing(attempt);
    }
  });
  watch(() => target().follow && link()?.canPair, auto => {
    const id = target().envId;
    if (auto && !attempted.has(id)) {
      attempted.add(id);
      void connect(false);
    }
  });
  return { connect, problem };
}

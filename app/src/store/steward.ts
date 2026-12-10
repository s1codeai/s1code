import { signal } from "nsh";
import { t } from "nsh/i18n";
import { Client } from "s1-native";
import { storageSize } from "../i18n/format";
import { watch } from "../lib/reactive";
import { setDrawerOpen, setSettingsOpen } from "../shared/dialogs";
import { showToast } from "../ui/Toast";
import { forgePage, openThread, preferredGroupProject } from "./selection";
import { eachEnvironment, isLive, stewardsIn, workspacesIn } from "./session";
import type {
  ActionResult,
  ProjectGroupView,
  ProposalView,
  StewardAskResultView,
  StewardConfigureOptions,
  StewardDigestView,
  StewardPatrolReportView,
  StewardProposalResultView,
  StewardStateView,
  StewardSummaryView,
  ThreadView,
} from "./types";

function listeners<A extends unknown[]>() {
  const all = new Set<(...args: A) => void>();
  return {
    emit(...args: A) {
      for (const listener of all) listener(...args);
    },
    add(listener: (...args: A) => void): () => void {
      all.add(listener);
      return () => {
        all.delete(listener);
      };
    },
  };
}

const digestListeners = listeners<[envId: string, digest: StewardDigestView]>();
const proposalListeners = listeners<[envId: string, proposal: ProposalView]>();
const dialogTarget = signal<{ envId: string; projectId: string } | null>(null);
const seenDigests = new Set<string>();

eachEnvironment((envId) => {
  const stops = [
    Client.listenStewardDigest(envId, (digest) => digestListeners.emit(envId, digest)),
    Client.listenStewardProposal(envId, (proposal) => proposalListeners.emit(envId, proposal)),
  ];
  return () => {
    for (const stop of stops) stop();
  };
});

export { stewardsIn };
export const onStewardDigest = digestListeners.add;
export const onStewardProposal = proposalListeners.add;
export const stewardDialogTarget = () => dialogTarget();

export function openStewardDialog(envId: string, projectId: string) {
  dialogTarget.set({ envId, projectId });
}

export function closeStewardDialog() {
  dialogTarget.set(null);
}

export function stewardOf(envId: string, projectId: string): StewardSummaryView | undefined {
  return stewardsIn(envId).find((item) => item.projectId === projectId);
}

export function stewardForGroup(group: ProjectGroupView): StewardSummaryView | undefined {
  const preferred = preferredGroupProject(group);
  const ordered = [
    preferred,
    ...group.members.filter((member) => !(member.envId === preferred.envId && member.projectId === preferred.projectId)),
  ];
  const candidates = ordered
    .map((member) => stewardOf(member.envId, member.projectId))
    .filter((summary): summary is StewardSummaryView => summary !== undefined);
  const attention = candidates
    .filter((summary) => summary.enabled && summary.openProposalCount > 0)
    .sort((left, right) => right.openProposalCount - left.openProposalCount);
  if (attention[0]) return attention[0];
  return candidates.find((summary) => summary.enabled) ?? stewardOf(group.representative.envId, group.representative.projectId);
}

export function isStewardThread(thread: ThreadView | undefined): boolean {
  if (!thread) return false;
  return stewardOf(thread.envId, thread.projectId)?.threadId === thread.threadId;
}

export function fetchStewardState(envId: string, projectId: string): Promise<StewardStateView> {
  return Client.stewardGet(envId, projectId);
}

export function configureSteward(envId: string, projectId: string, options: StewardConfigureOptions): Promise<StewardStateView> {
  return Client.stewardConfigure(envId, projectId, options);
}

export function runStewardPatrol(envId: string, projectId: string): Promise<StewardPatrolReportView> {
  return Client.stewardPatrol(envId, projectId);
}

export function approveStewardProposal(envId: string, proposalId: string): Promise<StewardProposalResultView> {
  return Client.stewardApproveProposal(envId, proposalId);
}

export function dismissStewardProposal(envId: string, proposalId: string, reason?: string): Promise<StewardProposalResultView> {
  return Client.stewardDismissProposal(envId, proposalId, reason);
}

export function snoozeStewardProposal(envId: string, proposalId: string, until: number): Promise<StewardProposalResultView> {
  return Client.stewardSnoozeProposal(envId, proposalId, until);
}

export function saveStewardMemory(
  envId: string,
  projectId: string,
  target: "soul" | "memory",
  content: string,
): Promise<ActionResult> {
  return Client.stewardUpdateMemory(envId, projectId, target, content);
}

export async function askSteward(envId: string, projectId: string, prompt?: string): Promise<StewardAskResultView> {
  const result = await Client.stewardAsk(envId, projectId, prompt);
  if (result.ok && result.threadId) {
    setSettingsOpen(false);
    setDrawerOpen(false);
    forgePage.set(null);
    closeStewardDialog();
    openThread(result.threadId, envId);
  }
  return result;
}

function digestDetail(digest: StewardDigestView): string {
  if (digest.failedCiCount > 0 && digest.reclaimableBytes > 0) {
    return t("steward.digest.detailCiAndDisk", {
      open: digest.openCount,
      failedCi: digest.failedCiCount,
      bytes: storageSize(digest.reclaimableBytes),
    });
  }
  if (digest.failedCiCount > 0) {
    return t("steward.digest.detailCi", {
      open: digest.openCount,
      failedCi: digest.failedCiCount,
    });
  }
  if (digest.reclaimableBytes > 0) {
    return t("steward.digest.detailDisk", {
      open: digest.openCount,
      bytes: storageSize(digest.reclaimableBytes),
    });
  }
  return t("steward.digest.detailOpen", { open: digest.openCount });
}

export function trackStewardDigests() {
  watch(isLive, (live) => {
    if (!live) return;
    return onStewardDigest((envId, digest) => {
      const key = `steward-digest:${envId}:${digest.projectId}:${digest.generatedAt}`;
      if (seenDigests.has(key)) return;
      seenDigests.add(key);
      const project = workspacesIn(envId).find((item) => item.projectId === digest.projectId);
      const projectName = project?.name ?? digest.projectId;
      showToast(() => t("steward.digest.toastTitle", { project: projectName }), {
        key,
        detail: () => digestDetail(digest),
        action: {
          label: () => t("steward.digest.review"),
          onPress: () => openStewardDialog(envId, digest.projectId),
        },
      });
    });
  });
}

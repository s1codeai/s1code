import { signal } from "nsh";
import { Client } from "s1-native";
import { watch } from "../lib/reactive";
import { setDrawerOpen, setSettingsOpen } from "../shared/dialogs";
import { forgePage, openThread, preferredGroupProject } from "./selection";
import { eachEnvironment, stewardsIn } from "./session";
import type {
  ActionResult,
  ProjectGroupView,
  ProposalView,
  StewardAskResultView,
  StewardConfigureOptions,
  StewardDigestView,
  StewardPatrolReportView,
  StewardProposalResultView,
  StewardSetupPreviewView,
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
const stateCache = signal<Record<string, StewardStateView>>({});
const inflightStates = new Map<string, Promise<StewardStateView>>();

function stateKey(envId: string, projectId: string): string {
  return `${envId}:${projectId}`;
}

function upsertProposalList(list: ProposalView[], next: ProposalView): ProposalView[] {
  const index = list.findIndex((item) => item.proposalId === next.proposalId);
  if (index < 0) return [next, ...list];
  return list.map((item, at) => (at === index ? next : item));
}

function storeState(envId: string, projectId: string, loaded: StewardStateView) {
  if (!loaded.ok) return;
  const key = stateKey(envId, projectId);
  stateCache.update((current) => ({ ...current, [key]: loaded }));
}

function storeProposal(envId: string, proposal: ProposalView) {
  const key = stateKey(envId, proposal.projectId);
  stateCache.update((current) => {
    const existing = current[key];
    if (!existing) return current;
    return {
      ...current,
      [key]: { ...existing, proposals: upsertProposalList(existing.proposals, proposal) },
    };
  });
}

eachEnvironment((envId) => {
  const stops = [
    Client.listenStewardDigest(envId, (digest) => digestListeners.emit(envId, digest)),
    Client.listenStewardProposal(envId, (proposal) => {
      storeProposal(envId, proposal);
      proposalListeners.emit(envId, proposal);
    }),
  ];
  return () => {
    for (const stop of stops) stop();
  };
});

export { stewardsIn };
export const onStewardDigest = digestListeners.add;
export const onStewardProposal = proposalListeners.add;
export const stewardDialogTarget = () => dialogTarget();

export function localTimezone(): string | undefined {
  try {
    return Intl.DateTimeFormat().resolvedOptions().timeZone || undefined;
  } catch {
    return undefined;
  }
}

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

export function cachedStewardState(envId: string, projectId: string): StewardStateView | undefined {
  return stateCache()[stateKey(envId, projectId)];
}

export function cachedProposal(envId: string, projectId: string, proposalId: string): ProposalView | undefined {
  return cachedStewardState(envId, projectId)?.proposals.find((item) => item.proposalId === proposalId);
}

export function fetchStewardState(envId: string, projectId: string): Promise<StewardStateView> {
  const key = stateKey(envId, projectId);
  const pending = inflightStates.get(key);
  if (pending) return pending;
  const request = Client.stewardGet(envId, projectId).then((loaded) => {
    storeState(envId, projectId, loaded);
    return loaded;
  }).finally(() => {
    inflightStates.delete(key);
  });
  inflightStates.set(key, request);
  return request;
}

export function watchStewardProject(envId: () => string | null | undefined, projectId: () => string | null | undefined) {
  watch(() => {
    const e = envId();
    const p = projectId();
    if (!e || !p) return "";
    const summary = stewardOf(e, p);
    return `${e}/${p}:${summary?.enabled ?? false}:${summary?.status ?? ""}:${summary?.openProposalCount ?? 0}:${summary?.lastPatrolAt ?? 0}:${summary?.nextReportAt ?? 0}`;
  }, (token) => {
    if (!token) return;
    const e = envId();
    const p = projectId();
    if (e && p) void fetchStewardState(e, p);
  });
}

export function interpretSteward(
  envId: string,
  projectId: string,
  instruction: string,
  timezone?: string,
): Promise<StewardSetupPreviewView> {
  return Client.stewardInterpret(envId, projectId, { instruction, timezone });
}

export async function configureSteward(
  envId: string,
  projectId: string,
  options: StewardConfigureOptions,
): Promise<StewardStateView> {
  const loaded = await Client.stewardConfigure(envId, projectId, options);
  storeState(envId, projectId, loaded);
  return loaded;
}

export function runStewardPatrol(
  envId: string,
  projectId: string,
  deliverBriefing?: boolean,
): Promise<StewardPatrolReportView> {
  return Client.stewardPatrol(
    envId,
    projectId,
    deliverBriefing === undefined ? undefined : { deliverBriefing },
  );
}

export async function approveStewardProposal(envId: string, proposalId: string): Promise<StewardProposalResultView> {
  const result = await Client.stewardApproveProposal(envId, proposalId);
  if (result.ok && result.proposal) storeProposal(envId, result.proposal);
  return result;
}

export async function dismissStewardProposal(
  envId: string,
  proposalId: string,
  reason?: string,
): Promise<StewardProposalResultView> {
  const result = await Client.stewardDismissProposal(envId, proposalId, reason);
  if (result.ok && result.proposal) storeProposal(envId, result.proposal);
  return result;
}

export async function snoozeStewardProposal(
  envId: string,
  proposalId: string,
  until: number,
): Promise<StewardProposalResultView> {
  const result = await Client.stewardSnoozeProposal(envId, proposalId, until);
  if (result.ok && result.proposal) storeProposal(envId, result.proposal);
  return result;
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

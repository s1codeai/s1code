import { View } from "nsh";
import { t } from "nsh/i18n";
import { joinParts, tn } from "../../i18n/format";
import { shortPath } from "../../shared/names";
import type { PullRequestView, ThreadView } from "../../store/types";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { Spinner, Swap } from "../../ui/motion";
import type { Tone } from "../../ui/styles";
import { prState, pullRequestTone } from "../thread/PullRequests";

export type GitMarkKind = "setup" | "problem" | "pr" | "ahead" | "dirty" | "clean";

export type GitMarkState = { kind: GitMarkKind; pr?: PullRequestView };

const icons: Record<Exclude<GitMarkKind, "setup">, IconName> = {
  problem: "branch",
  pr: "pull-request",
  ahead: "push",
  dirty: "diff",
  clean: "branch",
};

function pullRequestOf(thread: ThreadView): PullRequestView | undefined {
  return thread.pullRequests.find((pr) => pr.state) ?? thread.pullRequests[0] ?? (thread.worktreePath ? thread.gitStatus?.pr ?? undefined : undefined);
}

export function checkoutMismatch(thread: ThreadView): boolean {
  return Boolean(thread.gitStatus && thread.branch && thread.gitStatus.branch !== thread.branch);
}

function unpushed(thread: ThreadView): number {
  const status = thread.gitStatus;
  if (!status) return 0;
  if (status.hasUpstream) return status.ahead;
  const lines = status.branchChanges?.lines;
  return lines && lines.insertions + lines.deletions > 0 ? Math.max(status.ahead, 1) : 0;
}

export function gitMarkState(thread: ThreadView): GitMarkState | null {
  const setup = thread.worktreeSetup;
  if (setup && setup !== "failed" && setup !== "cancelled" && setup !== "sparsePatternsUnavailable") return { kind: "setup" };
  if (thread.worktreeRecovery || setup === "failed" || (thread.worktreePath && checkoutMismatch(thread))) return { kind: "problem" };
  const pr = pullRequestOf(thread);
  if (pr) return { kind: "pr", pr };
  if (!thread.worktreePath) return null;
  if (unpushed(thread) > 0) return { kind: "ahead" };
  if ((thread.gitStatus?.dirtyFiles ?? 0) > 0) return { kind: "dirty" };
  return { kind: "clean" };
}

function tone(state: GitMarkState): Tone {
  const tones: Record<Exclude<GitMarkKind, "setup">, () => Tone> = {
    problem: () => "warning",
    pr: () => (state.pr ? pullRequestTone(state.pr) : "3"),
    ahead: () => "3",
    dirty: () => "3",
    clean: () => "4",
  };
  return state.kind === "setup" ? "4" : tones[state.kind]();
}

export function gitMarkLabel(thread: ThreadView, state: GitMarkState, checkout: string, place: "row" | "card"): string {
  const onBranch = (text: string) => place === "card" ? [text, checkout].join(" · ") : joinParts([checkout, text]);
  const labels: Record<GitMarkKind, () => string> = {
    setup: () => t("sidebar.git.setup"),
    problem: () => checkout,
    pr: () => thread.pullRequests.length > 1 ? t("pr.chipCount", { count: thread.pullRequests.length })
      : t("sidebar.git.pullRequest", { number: state.pr?.number ?? 0, state: state.pr ? prState(state.pr) : "" }),
    ahead: () => onBranch(tn("sidebar.git.ahead", unpushed(thread))),
    dirty: () => onBranch(tn("sidebar.git.dirty", thread.gitStatus?.dirtyFiles ?? 0)),
    clean: () => {
      const path = shortPath(thread.worktreePath ?? "");
      return t("sidebar.checkoutLocation", { checkout, path: place === "card" ? path.split(/[\\/]/).slice(-3).join("/") : path });
    },
  };
  return labels[state.kind]();
}

export function GitMark(props: { thread: ThreadView; state: GitMarkState; label: string; testID?: string }) {
  const icon = () => (props.state.kind === "setup" ? undefined : icons[props.state.kind]);
  return (
    <View testID={props.testID} accessibilityLabel={props.label} class="size-3.5 shrink-0 items-center justify-center">
      <Swap value={`${props.state.kind}:${tone(props.state)}`} identity={`${props.thread.envId}:${props.thread.threadId}`}>
        <If when={icon()} else={<Spinner tone="4" />}>
          {(name) => <Icon name={name()} size={14} tone={tone(props.state)} />}
        </If>
      </Swap>
    </View>
  );
}

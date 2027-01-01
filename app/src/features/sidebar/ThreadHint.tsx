import { computed, platform, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { joinDots, tn } from "../../i18n/format";
import { DiffCounts } from "../../shared/DiffCounts";
import { agentKind, threadModelLabel } from "../../shared/models";
import { agentName, environmentName, threadTitle, workspaceName } from "../../shared/names";
import { environmentOf, isOnline, isScratchThread, LOCAL, parentOf, projectOf } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { AgentLogo } from "../../ui/AgentLogo";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { errorStatus, StatusLine } from "../../ui/Status";
import type { Tone } from "../../ui/styles";
import { Txt } from "../../ui/Txt";
import { branchOf, syncText } from "../workbench/OpenInSummary";
import { checkoutMismatch, gitHintKind, type GitHintKind } from "./gitHint";
import { LinkLines } from "./LinkLines";
import { stateLabel } from "./StatusGlyph";
import { refusalOf, rowState, showsPause, threadAge, type RowState } from "./view";

type HintProps = { thread: ThreadView; plan: boolean; subthreads?: ThreadView[] };

const tones: Record<RowState, Tone> = {
  attention: "warning",
  working: "3",
  error: "destructive",
  waiting: "3",
  unread: "3",
  draft: "3",
  done: "3",
};

function notice({ thread, plan, subthreads }: HintProps): { text: string; tone: Tone } {
  const state = rowState(thread);
  const lasting = (label: string) => joinDots([label, threadAge(thread, "long")]);
  const children = subthreads?.map(rowState) ?? [];
  const waiting = children.filter((entry) => entry === "attention").length;
  const failed = children.filter((entry) => entry === "error").length;
  if (thread.waitingOnUser) return { text: lasting(t("state.needsYou")), tone: "warning" };
  if (waiting) return { text: tn("sidebar.subagentsWaiting", waiting), tone: "warning" };
  if (failed && state !== "attention" && state !== "working") return { text: tn("sidebar.subagentsFailed", failed), tone: "destructive" };
  if (plan) return { text: t("sidebar.planReady"), tone: "warning" };
  if (showsPause(thread, state)) return { text: t("workstream.paused"), tone: "3" };
  return { text: state === "done" ? threadAge(thread, "ago") : lasting(stateLabel(state)), tone: tones[state] };
}

function badge(label: string, tone: Tone = "3", icon?: IconName) {
  return (
    <View class="shrink-0 flex-row items-center gap-1">
      <If when={icon}>{(name) => <Icon name={name()} size={14} tone={tone} />}</If>
      <Txt size="small" tone={tone} lines={1} tabular>{label}</Txt>
    </View>
  );
}

function problemLabel(thread: ThreadView): string {
  if (checkoutMismatch(thread)) return t("sidebar.git.mismatch");
  const lost = thread.worktreeRemoved && !thread.worktreeRecovery || thread.worktreeRecovery === "missing";
  return lost ? t("worktree.missing") : t("sidebar.git.unavailable");
}

function gitBadge(thread: ThreadView, kind: GitHintKind) {
  const status = thread.gitStatus;
  const lines = status?.workingTree;
  const badges: Record<GitHintKind, () => JSX.Element> = {
    setup: () => badge(t("sidebar.git.setup")),
    problem: () => badge(problemLabel(thread), "warning", "alert-circle"),
    removed: () => badge(t("sidebar.git.removed")),
    dirty: () => <DiffCounts compact added={lines?.insertions ?? 0} removed={lines?.deletions ?? 0} />,
    files: () => badge(tn("tools.files", status?.dirtyFiles ?? 0), "2", "file"),
    sync: () => badge(syncText(thread, true), "2"),
    pr: () => undefined,
    clean: () => badge(t("envbar.gitClean")),
    unknown: () => badge(t("sidebar.git.unknown")),
  };
  return badges[kind]();
}

function locationText(text: string) {
  if (platform.os === "web" && text.length > 14) {
    const chars = Array.from(text);
    const part = chars.length - chars.lastIndexOf("/") - 1;
    const keep = part >= 4 && part <= 16 && part < chars.length - 4 ? part : 10;
    return (
      <View class="min-w-0 flex-1 flex-row" accessibilityLabel={text}>
        <Txt size="small" tone="2" lines={1} shrink>{chars.slice(0, -keep).join("")}</Txt>
        <Txt size="small" tone="2" lines={1}>{chars.slice(-keep).join("")}</Txt>
      </View>
    );
  }
  return <Txt size="small" tone="2" lines={1} middle grow>{text}</Txt>;
}

function location(thread: ThreadView, kind: GitHintKind | null, offline: boolean) {
  const machine = thread.envId !== LOCAL ? environmentName(environmentOf(thread.envId), thread.envId) : undefined;
  const branch = branchOf(thread);
  const label = branch && thread.worktreeMembers > 1 ? t("sidebar.checkoutShared", { branch, count: thread.worktreeMembers }) : branch;
  const place = offline ? machine : label ?? (kind ? t("worktree.branchUnknown") : workspaceName(projectOf(thread)));
  const text = machine && !offline && place ? joinDots([machine, place]) : place;
  const localIcon = branch || kind ? "branch" : "folder";
  const mismatch = !offline && kind === "problem" && thread.branch && checkoutMismatch(thread)
    ? t("sidebar.checkoutMismatch", { expected: thread.branch, actual: branch ?? t("envbar.detached") })
    : undefined;
  return (
    <View class="min-w-0 flex-1 flex-row items-center gap-1.5" accessibilityLabel={mismatch}>
      <Icon name={offline ? "cloud" : localIcon} size={14} />
      {locationText(text ?? "")}
    </View>
  );
}

function details(thread: ThreadView) {
  const offline = thread.envId !== LOCAL && !isOnline(thread.envId);
  if (offline) return <>{location(thread, null, true)}{badge(t("settings.env.offline"), "warning")}</>;
  const project = projectOf(thread);
  const kind = gitHintKind(thread) ?? (project?.repositoryIdentity ? "unknown" : null);
  if (kind) return <>{location(thread, kind, false)}{gitBadge(thread, kind)}</>;
  const agent = <AgentLogo kind={agentKind(thread.agentId, thread.envId)} cloud={thread.cloud} mono="3" size={14} />;
  if (isScratchThread(thread) || !project) {
    return (
      <>
        <View class="min-w-0 flex-1 flex-row items-center gap-1.5">
          {agent}
          <Txt grow size="small" tone="2" lines={1}>{threadModelLabel(thread)}</Txt>
        </View>
        {badge(t("new.noWorkspace"))}
      </>
    );
  }
  if (parentOf(thread)) {
    return (
      <View class="min-w-0 flex-1 flex-row items-center gap-1.5">
        {agent}
        <Txt testID="thread-hint-model" grow size="small" tone="2" lines={1}>{threadModelLabel(thread)}</Txt>
      </View>
    );
  }
  return <>{location(thread, null, false)}<View class="shrink-0 flex-row items-center gap-1">
    {agent}<Txt size="small" tone="3" lines={1}>{agentName(thread.agentId, thread.envId)}</Txt>
  </View></>;
}

export function ThreadHint(props: HintProps) {
  const status = computed(() => notice(props));
  return (
    <View testID="hint-text" class="min-w-0 gap-0.5">
      <View class="flex-row items-center gap-3">
        <Txt grow size="ui" weight="medium" lines={1}>{threadTitle(props.thread)}</Txt>
        <View class="max-w-[50%]">
          <Txt testID="thread-hint-status" size="small" tone={status().tone} lines={1} tabular>{status().text}</Txt>
        </View>
      </View>
      <If when={refusalOf(props.thread)} else={
        <View testID="thread-hint-detail" class="flex-row items-center gap-3">{details(props.thread)}</View>
      }>
        {(reason) => <StatusLine status={errorStatus(reason(), { testID: "thread-hint-refused" })} multiline />}
      </If>
      <If when={!parentOf(props.thread)}>
        <LinkLines thread={props.thread} />
      </If>
    </View>
  );
}

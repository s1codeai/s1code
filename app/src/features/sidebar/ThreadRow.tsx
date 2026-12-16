import { cleanup, computed, signal, View, type Motion } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { currentEnvId, currentThreadId, forgePage, selectedLaunch } from "../../store/selection";
import { environmentOf, isInterrupted, isLive, isScratchThread, LOCAL, threadKey } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { AgentLogo, type LogoTone } from "../../ui/AgentLogo";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { InlineInput } from "../../ui/InlineInput";
import { isNarrow } from "../../ui/layout";
import { Pressable } from "../../ui/Pressable";
import { ListItem } from "../../ui/ListItem";
import { ContextMenu, Menu, MenuIconTrigger } from "../../ui/Menu";
import { HoverCard, Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { agentKind, threadModelLabel } from "../../shared/models";
import { environmentName, threadTitle } from "../../shared/names";
import { revealThread } from "../shell/navigation";
import { activeSideChat } from "../../shared/panes";
import { isRenaming } from "../../shared/rename";
import { setDrawerOpen } from "../../shared/dialogs";
import { archiveAction, finishThreadRename, pinAction } from "./actions";
import { checkoutMismatch, gitHintKind, gitHintLabel, pullRequestMark, pullRequestsLabel, threadPullRequests } from "./gitHint";
import { LinkedBadge } from "./LinkedBadge";
import { PullRequestMark } from "./PullRequestMark";
import { StatusGlyph } from "./StatusGlyph";
import { ThreadMenu } from "./ThreadMenu";
import { hiddenUrgency, isFolded, rowState, threadAge, toggleFolded, type RowState } from "./view";
import { pressGate, rowsMayMove, trackRow, type PressGate } from "./shiftGuard";

function checkoutLabel(thread: ThreadView): string {
  if (thread.worktreeSetup === "failed") return t("worktree.setup.failed");
  if (thread.worktreeRecovery) return t("thread.worktreeUnavailable");
  const verified = thread.gitStatus;
  const expected = thread.branch;
  if (expected && checkoutMismatch(thread)) {
    return t("sidebar.checkoutMismatch", { expected, actual: verified?.branch ?? t("envbar.detached") });
  }
  const branch = verified?.branch ?? expected ?? t("worktree.branchUnknown");
  return thread.worktreeMembers > 1
    ? t("sidebar.checkoutShared", { branch, count: thread.worktreeMembers })
    : branch;
}

function ownHint(thread: ThreadView, plan: boolean): string {
  const kind = gitHintKind(thread);
  if (kind === "problem") return checkoutLabel(thread);
  if (plan) return t("sidebar.planReady");
  if (kind) return gitHintLabel(thread, kind, checkoutLabel(thread));
  return [threadModelLabel(thread), isScratchThread(thread) && t("new.noWorkspace")].filter(Boolean).join(" · ");
}

function childrenHint(children: ThreadView[]): string[] {
  const states = children.map(rowState);
  const count = (state: RowState) => states.filter((entry) => entry === state).length;
  const waiting = count("attention");
  const failed = count("error");
  return [waiting > 0 && tn("sidebar.subagentsWaiting", waiting), failed > 0 && tn("sidebar.subagentsFailed", failed)].filter((part): part is string => Boolean(part));
}

function threadHint(thread: ThreadView, plan: boolean, children: ThreadView[]): string {
  const machine = thread.envId !== LOCAL ? environmentName(environmentOf(thread.envId), thread.envId) : undefined;
  return [...childrenHint(children), ownHint(thread, plan), machine].filter(Boolean).join(" · ");
}

function HoverActions(props: { thread: ThreadView; gate: PressGate }) {
  const archive = () => archiveAction(props.thread);
  return (
    <IconButton
      icon={archive().icon}
      label={archive().label}
      tooltip={<Tip label={archive().label} placement="top" />}
      onPressDown={props.gate.down}
      onPress={() => {
        if (props.gate.take()) archive().run();
      }}
      testID={`thread-archive-${props.thread.threadId}`}
    />
  );
}

function PinMark(props: { thread: ThreadView; gate: PressGate }) {
  const hovered = signal(false);
  const pin = () => pinAction(props.thread);
  return (
    <If when={isLive()} else={
      <View testID={`thread-pinned-${props.thread.threadId}`} accessibilityLabel={t("sidebar.pinned")}>
        <Icon name="pin" size={14} tone="4" />
      </View>
    }>
      <Pressable
        testID={`thread-pinned-${props.thread.threadId}`}
        label={pin().label}
        shape="glyph"
        tooltip={<Tip label={pin().label} placement="top" />}
        onHoverChange={(value) => hovered.set(value)}
        onPressDown={props.gate.down}
        onPress={() => {
          if (props.gate.take()) pin().run();
        }}
      >
        <Icon name={hovered() ? pin().icon : "pin"} size={14} tone={hovered() ? "1" : "4"} />
      </Pressable>
    </If>
  );
}

function markTone(state: RowState): LogoTone {
  if (state === "error") return "destructive";
  if (state === "working") return "1";
  return "3";
}

function ChildMark(props: { thread: ThreadView }) {
  const state = computed(() => rowState(props.thread));
  const kind = () => agentKind(props.thread.agentId, props.thread.envId);
  return (
    <If when={state() !== "attention"} else={<StatusGlyph state="attention" needsYou={props.thread.waitingOnUser} testID={`glyph-${props.thread.threadId}`} />}>
      <AgentLogo kind={kind()} mono={markTone(state())} pulse={state() === "working"} testID={`glyph-${props.thread.threadId}`} />
    </If>
  );
}

const urgentStates: Record<RowState, boolean> = {
  attention: true,
  error: true,
  working: true,
  waiting: true,
  unread: false,
  draft: false,
  done: false,
};

function leadingState(own: RowState, hidden: RowState | null): RowState {
  return own === "attention" || hidden === null ? own : hidden;
}

function NarrowActions(props: { thread: ThreadView; foldable: boolean }) {
  return (
    <Menu
      label={t("thread.more")}
      width="narrow"
      trigger={<MenuIconTrigger icon="more" variant="row" testID={`thread-more-${props.thread.threadId}`} />}
    >
      <ThreadMenu thread={props.thread} renameIn="row" foldable={props.foldable} />
    </Menu>
  );
}

export function RemoteMark(props: { envId: string; testID?: string }) {
  return (
    <View testID={props.testID} accessibilityLabel={t("top.environment", { name: environmentName(environmentOf(props.envId), props.envId) })}>
      <Icon name="cloud" size={14} tone={isInterrupted(props.envId) ? "warning" : "4"} />
    </View>
  );
}

export function RowAge(props: { label: string }) {
  return (
    <View class="min-w-7 items-center" classList={{ "-mr-1.5": !isNarrow() }}>
      <Txt testID="row-label" size="small" opticalCenter="label" tone="4" lines={1} tabular>{props.label}</Txt>
    </View>
  );
}

export function ThreadRow(props: { thread: ThreadView; motion?: Motion; nested?: boolean; subthreads?: ThreadView[]; grouped?: boolean; leaving?: boolean }) {
  const leaving = () => props.leaving === true;
  const gate = pressGate(() => threadKey(props.thread));
  let untrack: (() => void) | undefined;
  cleanup(() => untrack?.());
  const child = () => props.thread.parentThreadId != null;
  const foldable = () => !child() && (props.subthreads?.length ?? 0) > 0;
  const folded = () => foldable() && isFolded(props.thread);
  const selected = () => {
    if (forgePage()) return false;
    const { envId, threadId } = props.thread;
    const side = activeSideChat();
    const launch = selectedLaunch();
    return (currentThreadId() === threadId && currentEnvId() === envId)
      || (launch?.threadId === threadId && launch.choice.envId === envId)
      || (side?.threadId === threadId && side.envId === envId);
  };
  const ownState = computed(() => rowState(props.thread));
  const editing = computed(() => isRenaming(threadKey(props.thread), "row"));
  const state = computed(() => leadingState(ownState(), folded() ? hiddenUrgency(props.subthreads ?? []) : null));
  const menuOpen = signal(false);
  const cardOpen = signal(false);
  const plan = () => props.thread.status === "completed" && props.thread.interactionMode === "plan" && ownState() !== "attention";
  const remote = () => !props.grouped && props.thread.envId !== LOCAL && !child();
  const pullRequests = () => (child() ? null : pullRequestMark(props.thread));
  const issue = () => (child() ? undefined : props.thread.issues[0]);
  const hasMarks = () => props.thread.pinned || remote() || pullRequests() !== null || issue() !== undefined || props.thread.runningSubagents > 0;
  const shownPlan = () => plan() && state() === ownState();
  const needsYou = () => props.thread.waitingOnUser && state() === ownState();
  const actions = () => {
    if (isNarrow()) return <NarrowActions thread={props.thread} foldable={foldable()} />;
    return isLive() ? <HoverActions thread={props.thread} gate={gate} /> : undefined;
  };
  const row = () => (
    <ListItem
      testID={`thread-${props.thread.threadId}`}
      label={threadTitle(props.thread)}
      indent={props.nested === true}
      dense
      editor={
        editing() ? (
          <InlineInput
            testID={`thread-rename-${props.thread.threadId}`}
            value={props.thread.title}
            label={t("more.rename")}
            onDone={(value) => finishThreadRename(props.thread, value)}
          />
        ) : undefined
      }
      tone={props.thread.archived || child() ? "3" : "2"}
      selected={selected()}
      leading={
        <View class="w-[18px] shrink-0 items-center">
          <If when={!child()} else={<ChildMark thread={props.thread} />}>
            <StatusGlyph plan={shownPlan()} needsYou={needsYou()} state={state()} identity={threadKey(props.thread)} testID={`glyph-${props.thread.threadId}`} />
          </If>
        </View>
      }
      disclosure={
        foldable()
          ? {
              open: !folded(),
              keepLeading: urgentStates[state()] || shownPlan(),
              label: folded() ? t("sidebar.expandChildren") : t("sidebar.collapseChildren"),
              testID: `thread-fold-${props.thread.threadId}`,
              onToggle: () => toggleFolded(props.thread),
            }
          : undefined
      }
      actions={actions()}
      actionsOverlay
      trailing={hasMarks() ? (
        <View class="flex-row items-center gap-1">
          <If when={props.thread.pinned}>
            <PinMark thread={props.thread} gate={gate} />
          </If>
          <If when={remote()}>
            <RemoteMark envId={props.thread.envId} testID={`thread-env-${props.thread.threadId}`} />
          </If>
          <If when={pullRequests()}>
            {(mark) => (
              <LinkedBadge thread={props.thread} links={threadPullRequests(props.thread)}
                label={pullRequestsLabel(threadPullRequests(props.thread))}
                trigger={<PullRequestMark state={mark()} label={pullRequestsLabel(threadPullRequests(props.thread))}
                  identity={threadKey(props.thread)} testID={`thread-pull-requests-${props.thread.threadId}`} />} />
            )}
          </If>
          <If when={issue()}>
            {(issue) => <LinkedBadge thread={props.thread} links={props.thread.issues}
              label={t("issue.count", { count: props.thread.issues.length })}
              trigger={<View class="flex-row items-center gap-0.5" testID={`thread-issues-${props.thread.threadId}`}>
                <Icon name="info" size={14} tone="2" />
                <Txt size="small" opticalCenter="label" tone="2" tabular>{props.thread.issues.length === 1 ? issue().displayKey : `+${props.thread.issues.length}`}</Txt>
              </View>} />}
          </If>
          <If when={props.thread.runningSubagents > 0}>
            <View
              class="flex-row items-center gap-1"
              testID={`thread-subagents-${props.thread.threadId}`}
              accessibilityLabel={tn("sidebar.subagentsRunning", props.thread.runningSubagents)}
              tooltip={<Tip label={tn("sidebar.subagentsRunning", props.thread.runningSubagents)} />}
            >
              <Icon name="subagents" size={14} tone="3" />
              <Txt size="small" opticalCenter="label" tone="3" tabular>{String(props.thread.runningSubagents)}</Txt>
            </View>
          </If>
        </View>
      ) : undefined}
      trailingLabel={
        <If when={needsYou()} else={
          <If when={state() === "waiting"} else={<RowAge label={threadAge(props.thread)} />}>
            <Txt size="small" opticalCenter="label" tone="3" lines={1} testID={`thread-waiting-${props.thread.threadId}`}>{t("state.waiting")}</Txt>
          </If>
        }>
          <Txt size="small" opticalCenter="label" tone="2" lines={1} testID={`thread-needs-you-${props.thread.threadId}`}>{t("state.needsYou")}</Txt>
        </If>
      }
      onPressDown={gate.down}
      onPress={() => {
        if (!gate.take()) return;
        cardOpen.set(false);
        revealThread(props.thread);
        setDrawerOpen(false);
      }}
    />
  );
  return (
    <View
      class="w-full bg-sidebar"
      classList={{ "pointer-events-none": leaving() }}
      accessibilityElementsHidden={leaving()}
      style={props.motion?.style}
      ref={(view) => {
        untrack?.();
        untrack = trackRow(threadKey(props.thread), view);
      }}
      onLayout={rowsMayMove}
    >
    <If when={!isNarrow()} else={row()}>
      <ContextMenu
        onOpenChange={(open) => {
          menuOpen.set(open);
          if (open) cardOpen.set(false);
        }}
        trigger={
          <HoverCard
            title={threadTitle(props.thread)}
            detail={threadHint(props.thread, plan(), props.subthreads ?? [])}
            detailTone={gitHintKind(props.thread) === "problem" ? "warning" : "2"}
            open={cardOpen() && !menuOpen()}
            onOpenChange={(open) => cardOpen.set(open)}
            trigger={row()}
          />
        }
      >
        <ThreadMenu thread={props.thread} renameIn="row" foldable={foldable()} />
      </ContextMenu>
    </If>
    </View>
  );
}

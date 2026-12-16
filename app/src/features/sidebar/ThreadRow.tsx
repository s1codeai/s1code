import { cleanup, computed, signal, View, type JSX, type Motion } from "nsh";
import { t } from "nsh/i18n";
import { joinParts, tn } from "../../i18n/format";
import { currentEnvId, currentThreadId, forgePage, selectedLaunch } from "../../store/selection";
import { environmentOf, isInterrupted, isLive, isScratchThread, LOCAL, threadKey } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { AgentLogo, type LogoTone } from "../../ui/AgentLogo";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { InlineInput } from "../../ui/InlineInput";
import { isNarrow } from "../../ui/layout";
import { ListItem } from "../../ui/ListItem";
import { ContextMenu, Menu, MenuIconTrigger } from "../../ui/Menu";
import { selectionCursor } from "../../ui/selectionCursor";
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
import { familyState, isFolded, rowState, threadAge, toggleFolded, type RowState } from "./view";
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

function pauseHint(thread: ThreadView): string | false {
  if (thread.waitingOnUser) return t("state.needsYou");
  return rowState(thread) === "waiting" && t("state.waiting");
}

function threadHint(thread: ThreadView, plan: boolean, children: ThreadView[]): string {
  const machine = thread.envId !== LOCAL ? environmentName(environmentOf(thread.envId), thread.envId) : undefined;
  return [pauseHint(thread), ...childrenHint(children), ownHint(thread, plan), machine].filter(Boolean).join(" · ");
}

function RowAction(props: { action: ReturnType<typeof pinAction>; gate: PressGate; testID: string }) {
  return (
    <IconButton
      icon={props.action.icon}
      label={props.action.label}
      size={24}
      tooltip={<Tip label={props.action.label} placement="top" />}
      onPressDown={props.gate.down}
      onPress={() => {
        if (props.gate.take()) props.action.run();
      }}
      testID={props.testID}
    />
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

export function RemoteMark(props: { envIds: string[]; testID?: string }) {
  const name = () => joinParts(props.envIds.map((envId) => environmentName(environmentOf(envId), envId)));
  return (
    <View testID={props.testID} role="image" accessibilityLabel={t("top.environment", { name: name() })} class="shrink-0">
      <Icon name="cloud" size={14} tone={props.envIds.some(isInterrupted) ? "warning" : "4"} />
    </View>
  );
}

export function EdgeSlot(props: { children: JSX.Element }) {
  return <View class="min-w-7 items-center" classList={{ "-mr-1.5 ml-[3px]": !isNarrow() }}>{props.children}</View>;
}

export function RowAge(props: { label: string }) {
  return (
    <EdgeSlot>
      <Txt testID="row-label" size="small" tone="4" lines={1} tabular>{props.label}</Txt>
    </EdgeSlot>
  );
}

export function ThreadRow(props: { thread: ThreadView; motion?: Motion; nested?: boolean; subthreads?: ThreadView[]; grouped?: boolean }) {
  const cursor = selectionCursor();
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
  const state = computed(() => familyState(ownState(), folded() ? props.subthreads ?? [] : []));
  const menuOpen = signal(false);
  const cardOpen = signal(false);
  const plan = () => props.thread.status === "completed" && props.thread.interactionMode === "plan" && ownState() !== "attention";
  const remote = () => !props.grouped && props.thread.envId !== LOCAL && !child();
  const pullRequests = () => (child() ? null : pullRequestMark(props.thread));
  const issue = () => (child() ? undefined : props.thread.issues[0]);
  const hasMarks = () => pullRequests() !== null || issue() !== undefined || props.thread.runningSubagents > 0;
  const shownPlan = () => plan() && state() === ownState();
  const needsYou = () => props.thread.waitingOnUser && state() === ownState();
  const actions = () => {
    if (isNarrow()) return <NarrowActions thread={props.thread} foldable={foldable()} />;
    return isLive() ? <RowAction action={archiveAction(props.thread)} gate={gate} testID={`thread-archive-${props.thread.threadId}`} /> : undefined;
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
      mark={props.thread.pinned || remote() ? {
        rest: remote() ? <RemoteMark envIds={[props.thread.envId]} testID={`thread-env-${props.thread.threadId}`} /> : undefined,
        action: props.thread.pinned ? <RowAction action={{ ...pinAction(props.thread), icon: "pin" }} gate={gate} testID={`thread-pinned-${props.thread.threadId}`} /> : undefined,
      } : undefined}
      trailing={hasMarks() ? (
        <View class="flex-row items-center gap-1">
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
                <Txt size="small" tone="2" tabular>{props.thread.issues.length === 1 ? issue().displayKey : `+${props.thread.issues.length}`}</Txt>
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
              <Txt size="small" tone="3" tabular>{String(props.thread.runningSubagents)}</Txt>
            </View>
          </If>
        </View>
      ) : undefined}
      trailingLabel={<RowAge label={threadAge(props.thread)} />}
      cursor={cursor}
      onPressDown={gate.down}
      onPress={(event) => {
        if (!gate.take()) return;
        cursor.confirm(event);
        cardOpen.set(false);
        revealThread(props.thread);
        setDrawerOpen(false);
      }}
    />
  );
  return (
    <View
      class="w-full bg-sidebar"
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

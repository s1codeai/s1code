import { cleanup, computed, signal, View, type JSX, type Motion } from "nsh";
import { t } from "nsh/i18n";
import { joinParts, tn } from "../../i18n/format";
import { currentEnvId, currentThreadId, forgePage, selectedLaunch } from "../../store/selection";
import { environmentOf, isDone, isInterrupted, isLive, LOCAL, threadKey } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { AgentLogo, type LogoTone } from "../../ui/AgentLogo";
import { pressing } from "../../ui/failure";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { InlineInput } from "../../ui/InlineInput";
import { isNarrow } from "../../ui/layout";
import { ListItem } from "../../ui/ListItem";
import { Leaving } from "../../ui/motion";
import { ContextMenu, Menu, MenuIconTrigger } from "../../ui/Menu";
import { HoverCard, Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { agentKind } from "../../shared/models";
import { environmentName, threadTitle } from "../../shared/names";
import { revealThread } from "../shell/navigation";
import { activeSideChat } from "../../shared/panes";
import { isRenaming } from "../../shared/rename";
import { setDrawerOpen } from "../../shared/dialogs";
import { doneAction, finishThreadRename, pinAction } from "./actions";
import { pullRequestMark, pullRequestsLabel, threadPullRequests } from "./gitHint";
import { LinkedBadge } from "./LinkedBadge";
import { PullRequestMark } from "./PullRequestMark";
import { StatusGlyph } from "./StatusGlyph";
import { ThreadHint } from "./ThreadHint";
import { ThreadMenu } from "./ThreadMenu";
import { familyState, isFolded, isLeaving, refusalOf, rowState, threadAge, threadFailure, toggleFolded, type RowState } from "./view";
import { pressGate, rowsMayMove, trackRow, type PressGate } from "./shiftGuard";

function RowAction(props: { thread: ThreadView; action: ReturnType<typeof pinAction>; gate: PressGate; testID: string }) {
  return (
    <IconButton
      icon={props.action.icon}
      label={props.action.label}
      size={24}
      tooltip={<Tip label={props.action.label} placement="top" />}
      onPressDown={props.gate.down}
      onPress={() => {
        if (props.gate.take()) pressing(threadFailure(props.thread), props.action.run);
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
      <AgentLogo kind={kind()} size={14} mono={markTone(state())} pulse={state() === "working"} testID={`glyph-${props.thread.threadId}`} />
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
      failure={threadFailure(props.thread)}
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
  const leaving = () => isLeaving(props.thread) && isDone(props.thread);
  const actions = () => {
    if (leaving()) return undefined;
    if (isNarrow()) return <NarrowActions thread={props.thread} foldable={foldable()} />;
    return isLive() ? <RowAction thread={props.thread} action={doneAction(props.thread)} gate={gate} testID={`thread-archive-${props.thread.threadId}`} /> : undefined;
  };
  const row = () => (
    <ListItem
      testID={`thread-${props.thread.threadId}`}
      label={threadTitle(props.thread)}
      indent={props.nested === true}
      dense
      scrollLabel={cardOpen() && !menuOpen()}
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
      tone={isDone(props.thread) || child() ? "3" : "2"}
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
      holdHover={leaving()}
      mark={props.thread.pinned || remote() ? {
        rest: remote() ? <RemoteMark envIds={[props.thread.envId]} testID={`thread-env-${props.thread.threadId}`} /> : undefined,
        action: props.thread.pinned ? <RowAction thread={props.thread} action={{ ...pinAction(props.thread), icon: "pin" }} gate={gate} testID={`thread-pinned-${props.thread.threadId}`} /> : undefined,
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
      trailingLabel={<View classList={{ "opacity-0": leaving() }}>
        <If when={refusalOf(props.thread)} else={<RowAge label={threadAge(props.thread)} />}>
          {(reason) => (
            <EdgeSlot>
              <View testID={`thread-refused-${props.thread.threadId}`} role="image" accessibilityLabel={reason()}>
                <Icon name="alert-circle" size={14} tone="destructive" />
              </View>
            </EdgeSlot>
          )}
        </If>
      </View>}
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
    <Leaving when={leaving()}>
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
        failure={threadFailure(props.thread)}
        onOpenChange={(open) => {
          menuOpen.set(open);
          if (open) cardOpen.set(false);
        }}
        trigger={
          <HoverCard
            dense
            width={316}
            content={() => <ThreadHint thread={props.thread} plan={plan()} subthreads={props.subthreads} />}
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
    </Leaving>
  );
}

import { cleanup, computed, signal, View, type JSX, type Motion } from "nsh";
import { t } from "nsh/i18n";
import { joinParts } from "../../i18n/format";
import { currentEnvId, currentThreadId, forgePage, selectedLaunch } from "../../store/selection";
import { environmentOf, isDone, isInterrupted, isLive, LOCAL, parentOf, threadKey } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { AgentLogo, type LogoTone } from "../../ui/AgentLogo";
import { pressing } from "../../ui/failure";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { InlineInput } from "../../ui/InlineInput";
import { isNarrow } from "../../ui/layout";
import { ListItem } from "../../ui/ListItem";
import { PickIcon } from "../../ui/PickIcon";
import { Leaving, Spinner } from "../../ui/motion";
import { ContextMenu, Menu, MenuIconTrigger } from "../../ui/Menu";
import { HoverCard, Tip } from "../../ui/Tip";
import { slow, watch } from "../../lib/reactive";
import { Txt } from "../../ui/Txt";
import { agentKind } from "../../shared/models";
import { environmentName, threadTitle } from "../../shared/names";
import { revealThread } from "../shell/navigation";
import { activeSideChat } from "../../shared/panes";
import { isRenaming } from "../../shared/rename";
import { setDrawerOpen } from "../../shared/dialogs";
import { doneAction, finishThreadRename, pinAction } from "./actions";
import { pullRequestMark, pullRequestsLabel, threadPullRequests } from "./gitHint";
import { dismissRowCard, forgetRowCard, requestRowCard, rowCardOpen } from "./rowCard";
import { LinkMark } from "./LinkMark";
import { StatusGlyph } from "./StatusGlyph";
import { ThreadHint } from "./ThreadHint";
import { ThreadMenu } from "./ThreadMenu";
import { familyState, isBeingRemoved, isFolded, isLeaving, refusalOf, rowState, threadAge, threadFailure, toggleFolded, type RowState } from "./view";
import { pressGate, rowsMayMove, trackRow, type PressGate } from "./shiftGuard";

function RowAction(props: { thread: ThreadView; action: ReturnType<typeof pinAction>; gate: PressGate; testID: string }) {
  return (
    <IconButton
      icon={props.action.icon}
      label={props.action.label}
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
      <AgentLogo kind={kind()} size={14} cloud={props.thread.cloud} mono={markTone(state())} pulse={state() === "working"} testID={`glyph-${props.thread.threadId}`} />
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

function RowActions(props: { thread: ThreadView; gate: PressGate }) {
  return (
    <If when={isNarrow()} else={
      <RowAction thread={props.thread} action={doneAction(props.thread)} gate={props.gate} testID={`thread-archive-${props.thread.threadId}`} />
    }>
      <Menu
        label={t("thread.more")}
        failure={threadFailure(props.thread)}
        trigger={<MenuIconTrigger icon="more" variant="row" testID={`thread-more-${props.thread.threadId}`} />}
      >
        <ThreadMenu thread={props.thread} renameIn="row" />
      </Menu>
    </If>
  );
}

function ThreadLinks(props: { thread: ThreadView }) {
  const pullRequests = () => threadPullRequests(props.thread);
  return (
    <If when={pullRequestMark(props.thread)} else={
      <LinkMark thread={props.thread} links={props.thread.issues} label={t("issue.count", { count: props.thread.issues.length })}
        icon="info" tone="3" testID={`thread-issues-${props.thread.threadId}`} />
    }>
      {(mark) => (
        <LinkMark thread={props.thread} links={pullRequests()} label={pullRequestsLabel(pullRequests())}
          icon={mark().icon} tone={mark().tone} testID={`thread-pull-requests-${props.thread.threadId}`} />
      )}
    </If>
  );
}

export function RemoteMark(props: { envIds: string[]; testID?: string }) {
  const name = () => joinParts(props.envIds.map((envId) => environmentName(environmentOf(envId), envId)));
  return (
    <View testID={props.testID} role="image" accessibilityLabel={t("top.environment", { name: name() })} class="shrink-0">
      <Icon name="cloud" size={16} tone={props.envIds.some(isInterrupted) ? "warning" : "4"} />
    </View>
  );
}

export function EdgeSlot(props: { children: JSX.Element }) {
  return <View class="min-w-6 items-end">{props.children}</View>;
}

export function RowAge(props: { label: string }) {
  return (
    <EdgeSlot>
      <Txt testID="row-label" size="small" tone="4" lines={1} tabular>{props.label}</Txt>
    </EdgeSlot>
  );
}

function ProjectState(props: { thread: ThreadView; paused: boolean; state: RowState; needsYou: boolean }) {
  return (
    <EdgeSlot>
      <If when={props.state !== "done"} else={
        <If when={props.paused}>
          <View role="image" accessibilityLabel={t("workstream.paused")} testID={`project-paused-${props.thread.threadId}`}><Icon name="pause" size={16} tone="4" /></View>
        </If>
      }>
        <StatusGlyph state={props.state} needsYou={props.needsYou} identity={threadKey(props.thread)} testID={`glyph-${props.thread.threadId}`} />
      </If>
    </EdgeSlot>
  );
}

export function ThreadRow(props: { thread: ThreadView; motion?: Motion; nested?: boolean; subthreads?: ThreadView[]; grouped?: boolean }) {
  const gate = pressGate(() => threadKey(props.thread));
  let untrack: (() => void) | undefined;
  cleanup(() => untrack?.());
  const child = () => parentOf(props.thread) !== undefined;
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
  const cardKey = () => threadKey(props.thread);
  const cardOpen = () => rowCardOpen(cardKey());
  watch(cardKey, (key) => () => forgetRowCard(key));
  const plan = () => props.thread.status === "completed" && props.thread.interactionMode === "plan" && ownState() !== "attention";
  const project = () => props.thread.workstream;
  const linked = computed(() => !child() && (pullRequestMark(props.thread) !== null || props.thread.issues.length > 0));
  const remote = computed(() => !props.grouped && props.thread.envId !== LOCAL && !child() && !linked());
  const pinned = computed(() => props.thread.pinned);
  const marked = computed(() => pinned() || remote());
  const shownPlan = () => plan() && state() === ownState();
  const needsYou = () => props.thread.waitingOnUser && state() === ownState();
  const leaving = () => isLeaving(props.thread) && isDone(props.thread);
  const removing = slow(() => isBeingRemoved(props.thread));
  const actionable = computed(() => !leaving() && !removing() && (isNarrow() || isLive()));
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
        <View class="min-w-4.5 shrink-0 items-center">
          <If when={!project()} else={<PickIcon look={project() ?? {}} size={18} testID={`project-icon-${props.thread.threadId}`} />}>
          <If when={!child()} else={<ChildMark thread={props.thread} />}>
            <StatusGlyph plan={shownPlan()} needsYou={needsYou()} state={state()} identity={threadKey(props.thread)} testID={`glyph-${props.thread.threadId}`} />
          </If>
          </If>
        </View>
      }
      disclosure={
        foldable()
          ? {
              open: !folded(),
              keepLeading: !project() && (urgentStates[state()] || shownPlan()),
              label: folded() ? t("sidebar.expandChildren") : t("sidebar.collapseChildren"),
              testID: `thread-fold-${props.thread.threadId}`,
              onToggle: () => toggleFolded(props.thread),
            }
          : undefined
      }
      actions={actionable() ? <RowActions thread={props.thread} gate={gate} /> : undefined}
      actionsOverlay
      holdHover={leaving()}
      mark={marked() ? {
        rest: remote() ? <RemoteMark envIds={[props.thread.envId]} testID={`thread-env-${props.thread.threadId}`} /> : undefined,
        action: pinned() ? <RowAction thread={props.thread} action={{ ...pinAction(props.thread), icon: "pin" }} gate={gate} testID={`thread-pinned-${props.thread.threadId}`} /> : undefined,
      } : undefined}
      trailing={linked() ? <ThreadLinks thread={props.thread} /> : undefined}
      trailingLabel={<View classList={{ "opacity-0": leaving() }}>
        <If when={!removing()} else={<EdgeSlot><Spinner size={16} label={t("thread.deleting")} testID={`thread-removing-${props.thread.threadId}`} /></EdgeSlot>}>
          <If when={refusalOf(props.thread)} else={
            <If when={project()} else={<RowAge label={threadAge(props.thread)} />}>
              {(stream) => <ProjectState thread={props.thread} paused={stream().paused} state={state()} needsYou={needsYou()} />}
            </If>
          }>
            {(reason) => (
              <EdgeSlot>
                <View testID={`thread-refused-${props.thread.threadId}`} role="image" accessibilityLabel={reason()}>
                  <Icon name="alert-circle" size={16} tone="destructive" />
                </View>
              </EdgeSlot>
            )}
          </If>
        </If>
      </View>}
      onPressDown={gate.down}
      onPress={() => {
        if (!gate.take()) return;
        dismissRowCard();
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
          if (open) dismissRowCard();
        }}
        trigger={
          <HoverCard
            dense
            size="large"
            content={() => <ThreadHint thread={props.thread} plan={plan()} subthreads={props.subthreads} />}
            open={cardOpen() && !menuOpen()}
            onOpenChange={(open) => requestRowCard(cardKey(), open)}
            onYield={() => forgetRowCard(cardKey())}
            trigger={row()}
          />
        }
      >
        <ThreadMenu thread={props.thread} renameIn="row" />
      </ContextMenu>
    </If>
    </View>
    </Leaving>
  );
}

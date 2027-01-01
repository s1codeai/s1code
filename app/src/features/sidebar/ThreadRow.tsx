import { cleanup, computed, signal, View, type JSX, type Motion } from "nsh";
import { t } from "nsh/i18n";
import { joinParts } from "../../i18n/format";
import { currentEnvId, currentThreadId, forgePage, selectedLaunch } from "../../store/selection";
import { environmentOf, isDone, isInterrupted, isLive, LOCAL, parentOf, threadKey } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { AgentLogo } from "../../ui/AgentLogo";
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
import { dismissRowCard, forgetRowCard, requestRowCard, rowCardOpen } from "./rowCard";
import { StatusGlyph } from "./StatusGlyph";
import { ThreadHint } from "./ThreadHint";
import { ThreadMenu } from "./ThreadMenu";
import { isBeingRemoved, isFolded, isLeaving, refusalOf, rowState, showsPause, threadAge, threadFailure, toggleFolded, type RowState } from "./view";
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

export function RowStatus(props: {
  state: RowState; age: string; paused?: boolean; plan?: boolean; needsYou?: boolean; label?: string; identity?: string; id?: string;
}) {
  return (
    <EdgeSlot>
      <If when={!props.paused} else={
        <View role="image" accessibilityLabel={t("workstream.paused")} testID={`project-paused-${props.id}`}><Icon name="pause" size={16} tone="4" /></View>
      }>
        <If when={props.state !== "done" || props.plan} else={<Txt testID="row-label" size="small" tone="4" lines={1} tabular>{props.age}</Txt>}>
          <View class="w-4 items-center">
            <StatusGlyph state={props.state} plan={props.plan} needsYou={props.needsYou} label={props.label} identity={props.identity} testID={props.id && `glyph-${props.id}`} />
          </View>
        </If>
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
  const state = computed(() => rowState(props.thread));
  const editing = computed(() => isRenaming(threadKey(props.thread), "row"));
  const menuOpen = signal(false);
  const cardKey = () => threadKey(props.thread);
  const cardOpen = () => rowCardOpen(cardKey());
  watch(cardKey, (key) => () => forgetRowCard(key));
  const plan = () => props.thread.status === "completed" && props.thread.interactionMode === "plan" && !isDone(props.thread) && state() !== "attention" && state() !== "working";
  const project = () => props.thread.workstream;
  const remote = computed(() => !props.grouped && props.thread.envId !== LOCAL && !child());
  const pinned = computed(() => props.thread.pinned);
  const marked = computed(() => pinned() || remote());
  const leaving = () => isLeaving(props.thread) && isDone(props.thread);
  const removing = slow(() => isBeingRemoved(props.thread));
  const actionable = computed(() => !leaving() && !removing() && (isNarrow() || isLive()));
  const status = () => (
    <View classList={{ "opacity-0": leaving() }}>
      <If when={!removing()} else={<EdgeSlot><Spinner size={16} label={t("thread.deleting")} testID={`thread-removing-${props.thread.threadId}`} /></EdgeSlot>}>
        <If when={refusalOf(props.thread)} else={
          <RowStatus state={state()} age={threadAge(props.thread)} paused={showsPause(props.thread, state())} plan={plan()}
            needsYou={props.thread.waitingOnUser} identity={threadKey(props.thread)} id={props.thread.threadId} />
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
    </View>
  );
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
        <View class="h-4.5 min-w-4.5 shrink-0 items-center justify-center">
          <If when={project()}>{(look) => <PickIcon look={look()} size={18} testID={`project-icon-${props.thread.threadId}`} />}</If>
          <If when={child()}><AgentLogo kind={agentKind(props.thread.agentId, props.thread.envId)} size={14} cloud={props.thread.cloud} mono="3" /></If>
        </View>
      }
      disclosure={
        foldable()
          ? {
              open: !folded(),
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
      accessory={isNarrow() ? status() : undefined}
      trailingLabel={isNarrow() ? undefined : status()}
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

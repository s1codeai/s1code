import { cleanup, createMotion, signal, View } from "nsh";
import { arrival, departure } from "../../ui/motion";
import { t } from "nsh/i18n";
import { formatAge, tn } from "../../i18n/format";
import { currentEnvId, currentThreadId } from "../../store/selection";
import { agentOf, environmentOf, isLive, isOnline, LOCAL, rootOf, threadKey } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { AgentLogo, type LogoTone } from "../../ui/AgentLogo";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { InlineInput } from "../../ui/InlineInput";
import { isNarrow } from "../../ui/layout";
import { ListItem } from "../../ui/ListItem";
import { ContextMenu, HoverCard, Menu, MenuIconTrigger } from "../../ui/Menu";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { modelName } from "../../store/models";
import { agentName, environmentName, shortPath, threadTitle } from "../../shared/names";
import { EnvIndicator } from "../../shared/EnvIndicator";
import { revealThread } from "../shell/navigation";
import { activeSideChat } from "../../shared/panes";
import { isRenaming } from "../../shared/rename";
import { setDrawerOpen } from "../../shared/dialogs";
import { archiveAction, finishThreadRename, pinAction } from "./actions";
import { GitMark, checkoutMismatch, gitMarkLabel, gitMarkState } from "./GitMark";
import { StatusGlyph } from "./StatusGlyph";
import { ThreadMenu } from "./ThreadMenu";
import { hiddenUrgency, isFolded, rowState, toggleFolded, type RowState } from "./view";
import { pressGate, rowsMayMove, trackRow, type PressGate } from "./shiftGuard";

function agentSource(thread: ThreadView): string {
  const agent = agentOf(thread.agentId, thread.envId);
  const name = agentName(thread.agentId, thread.envId);
  return thread.modelId ? t("sidebar.agentModel", { agent: name, model: modelName(agent, thread.modelId) }) : name;
}

function checkoutLabel(thread: ThreadView): string {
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

function ThreadCard(props: { thread: ThreadView; plan: boolean }) {
  return (
    <>
      <Txt weight="medium" lines={2}>
        {threadTitle(props.thread)}
      </Txt>
      <If when={props.plan}>
        <View class="flex-row items-center gap-2">
          <Icon name="plan" size={14} tone="3" />
          <Txt size="small">{t("sidebar.planReady")}</Txt>
        </View>
      </If>
      <View class="flex-row items-start gap-2">
        <View class="pt-px">
          <Icon name="folder" size={14} tone="3" />
        </View>
        <View class="min-w-0 flex-1">
          <Txt size="small" tone="2" lines={2}>
            {shortPath(rootOf(props.thread) ?? "")}
          </Txt>
          <Txt size="small" tone="3" lines={1}>
            {t("sidebar.threadSource", { agent: agentSource(props.thread), env: environmentName(environmentOf(props.thread.envId), props.thread.envId) })}
          </Txt>
        </View>
      </View>
      <If when={props.thread.worktreePath}>
        <View class="flex-row items-center gap-2">
          <Icon name="branch" size={14} tone="3" />
          <Txt size="small" lines={2}>{checkoutLabel(props.thread)}</Txt>
        </View>
      </If>
      <If when={gitMarkState(props.thread)}>
        {(state) => (
          <If when={state().kind !== "clean" && state().kind !== "problem"}>
            <View class="flex-row items-center gap-2">
              <GitMark thread={props.thread} state={state()} label="" />
              <Txt size="small" lines={2}>{gitMarkLabel(props.thread, state(), checkoutLabel(props.thread))}</Txt>
            </View>
          </If>
        )}
      </If>
    </>
  );
}

function HoverActions(props: { thread: ThreadView; gate: PressGate }) {
  const pin = () => pinAction(props.thread);
  const archive = () => archiveAction(props.thread);
  return (
    <>
      <IconButton
        icon={pin().icon}
        size={24}
        label={pin().label}
        tooltip={<Tip label={pin().label} placement="top" />}
        onPressDown={props.gate.down}
        onPress={() => {
          if (props.gate.take()) pin().run();
        }}
        testID={`thread-pin-${props.thread.threadId}`}
      />
      <IconButton
        icon={archive().icon}
        size={24}
        label={archive().label}
        tooltip={<Tip label={archive().label} placement="top" />}
        onPressDown={props.gate.down}
        onPress={() => {
          if (props.gate.take()) archive().run();
        }}
        testID={`thread-archive-${props.thread.threadId}`}
      />
    </>
  );
}

function markTone(state: RowState): LogoTone {
  if (state === "error") return "destructive";
  if (state === "working") return "1";
  return "3";
}

function ChildMark(props: { thread: ThreadView }) {
  const state = () => rowState(props.thread);
  const kind = () => agentOf(props.thread.agentId, props.thread.envId)?.kind ?? props.thread.agentId;
  return (
    <If when={state() !== "attention"} else={<StatusGlyph state="attention" testID={`glyph-${props.thread.threadId}`} />}>
      <AgentLogo kind={kind()} mono={markTone(state())} testID={`glyph-${props.thread.threadId}`} />
    </If>
  );
}

function leadingState(own: RowState, hidden: RowState | null): RowState {
  return own === "attention" || hidden === null ? own : hidden;
}

function NarrowActions(props: { thread: ThreadView; foldable: boolean }) {
  return (
    <Menu
      label={t("thread.more")}
      width="narrow"
      trigger={<MenuIconTrigger icon="more" size={24} variant="row" testID={`thread-more-${props.thread.threadId}`} />}
    >
      <ThreadMenu thread={props.thread} renameIn="row" foldable={props.foldable} />
    </Menu>
  );
}

export function ThreadRow(props: { thread: ThreadView; nested?: boolean; subthreads?: ThreadView[]; showMachine?: boolean; arriving?: boolean; leaving?: boolean }) {
  const motion = createMotion({ enter: arrival(props.arriving) });
  const leaving = () => props.leaving === true;
  departure(motion, leaving);
  const gate = pressGate(() => threadKey(props.thread));
  let untrack: (() => void) | undefined;
  cleanup(() => untrack?.());
  const child = () => props.thread.parentThreadId != null;
  const foldable = () => !child() && (props.subthreads?.length ?? 0) > 0;
  const folded = () => foldable() && isFolded(props.thread);
  const selected = () => {
    const { envId, threadId } = props.thread;
    const side = activeSideChat();
    return (currentThreadId() === threadId && currentEnvId() === envId) || (side?.threadId === threadId && side.envId === envId);
  };
  const machineName = () => environmentName(environmentOf(props.thread.envId), props.thread.envId);
  const state = () => leadingState(rowState(props.thread), folded() ? hiddenUrgency(props.subthreads ?? []) : null);
  const menuOpen = signal(false);
  const cardOpen = signal(false);
  const plan = () => props.thread.status === "completed" && props.thread.interactionMode === "plan" && rowState(props.thread) !== "attention";
  const actions = () => {
    if (isNarrow()) return <NarrowActions thread={props.thread} foldable={foldable()} />;
    return isLive() ? <HoverActions thread={props.thread} gate={gate} /> : undefined;
  };
  const row = () => (
    <ListItem
      testID={`thread-${props.thread.threadId}`}
      label={threadTitle(props.thread)}
      indent={props.nested === true}
      editor={
        isRenaming(threadKey(props.thread), "row") ? (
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
        <View class="w-4 shrink-0 items-center">
          <If when={!child()} else={<ChildMark thread={props.thread} />}>
            <StatusGlyph plan={plan() && state() === rowState(props.thread)} state={state()} identity={threadKey(props.thread)} testID={`glyph-${props.thread.threadId}`} />
          </If>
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
      actions={actions()}
      accessory={props.showMachine ? (
        <View class="shrink-0" tooltip={<Tip label={machineName()} />}>
          <EnvIndicator envId={props.thread.envId} testID={`thread-env-${props.thread.threadId}`} />
        </View>
      ) : undefined}
      trailing={
        <View class="flex-row items-center gap-1.5">
          <If when={!props.showMachine && props.thread.envId !== LOCAL && !child()}>
            <View testID={`thread-env-${props.thread.threadId}`} accessibilityLabel={t("top.environment", { name: machineName() })}>
              <Icon name="cloud" size={14} tone={isOnline(props.thread.envId) ? "4" : "warning"} />
            </View>
          </If>
          <If when={gitMarkState(props.thread)}>
            {(mark) => (
              <GitMark
                thread={props.thread}
                state={mark()}
                label={gitMarkLabel(props.thread, mark(), checkoutLabel(props.thread))}
                testID={props.thread.worktreePath ? `thread-worktree-${props.thread.threadId}` : `thread-git-${props.thread.threadId}`}
              />
            )}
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
          <If
            when={state() === "working"}
            else={
              <If
                when={state() === "waiting"}
                else={<Txt size="small" tone="4" tabular>{formatAge(props.thread.updatedAt, Date.now(), true)}</Txt>}
              >
                <Txt size="small" tone="3" testID={`thread-waiting-${props.thread.threadId}`}>{t("state.waiting")}</Txt>
              </If>
            }
          >
            <Txt size="small" tone="focus" pulse testID={`thread-working-${props.thread.threadId}`}>{t("state.working")}</Txt>
          </If>
        </View>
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
      style={motion.style}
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
          <HoverCard open={cardOpen() && !menuOpen()} onOpenChange={(open) => cardOpen.set(open)} trigger={row()}>
            <ThreadCard thread={props.thread} plan={plan()} />
          </HoverCard>
        }
      >
        <ThreadMenu thread={props.thread} renameIn="row" foldable={foldable()} />
      </ContextMenu>
    </If>
    </View>
  );
}

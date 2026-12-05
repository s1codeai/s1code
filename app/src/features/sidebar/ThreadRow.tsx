import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatAge } from "../../i18n/format";
import { agents, currentThreadId, environmentOf, openThread, rootOf, source, threads, type ThreadView } from "../../store/client";
import { AgentLogo, type LogoTone } from "../../ui/AgentLogo";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { InlineInput } from "../../ui/InlineInput";
import { isNarrow } from "../../ui/layout";
import { ListItem } from "../../ui/ListItem";
import { ContextMenu, HoverCard, Menu, MenuIconTrigger } from "../../ui/Menu";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { modelName } from "../settings/common";
import { agentName, environmentName, shortPath } from "../shell/names";
import { activeSideChat, isRenaming, openSideChat, setDrawerOpen } from "../shell/state";
import { finishThreadRename, threadKey, toggleArchive, togglePin } from "./actions";
import { StatusGlyph } from "./StatusGlyph";
import { ThreadMenu } from "./ThreadMenu";
import { hiddenUrgency, isFolded, rowState, toggleFolded, type RowState } from "./view";

function agentSource(thread: ThreadView): string {
  const agent = agents().find((entry) => entry.agentId === thread.agentId);
  const name = agentName(thread.agentId);
  return thread.modelId ? t("sidebar.agentModel", { agent: name, model: modelName(agent, thread.modelId) }) : name;
}

function checkoutLabel(thread: ThreadView): string {
  if (thread.worktreeRecovery) return t("thread.worktreeUnavailable");
  const verified = thread.gitStatus;
  const expected = thread.branch;
  if (verified && expected && verified.branch !== expected) {
    return t("sidebar.checkoutMismatch", { expected, actual: verified.branch ?? t("envbar.detached") });
  }
  const branch = verified?.branch ?? expected ?? t("worktree.branchUnknown");
  return thread.worktreeMembers > 1
    ? t("sidebar.checkoutShared", { branch, count: thread.worktreeMembers })
    : branch;
}

function ThreadCard(props: { thread: ThreadView }) {
  return (
    <>
      <Txt weight="medium" lines={2}>
        {props.thread.title || t("thread.untitled")}
      </Txt>
      <View class="flex-row items-start gap-2">
        <View class="pt-px">
          <Icon name="folder" size={14} tone="3" />
        </View>
        <View class="min-w-0 flex-1">
          <Txt size="small" tone="2" lines={2}>
            {shortPath(rootOf(props.thread) ?? "")}
          </Txt>
          <Txt size="small" tone="3" lines={1}>
            {t("sidebar.threadSource", { agent: agentSource(props.thread), env: environmentName(environmentOf(props.thread.envId)) })}
          </Txt>
        </View>
      </View>
      <If when={props.thread.worktreePath}>
        <View class="flex-row items-center gap-2">
          <Icon name="branch" size={14} tone="3" />
          <Txt size="small" lines={2}>{checkoutLabel(props.thread)}</Txt>
        </View>
      </If>
    </>
  );
}

function HoverActions(props: { thread: ThreadView }) {
  const pinLabel = () => (props.thread.pinned ? t("thread.unpin") : t("thread.pin"));
  const archiveLabel = () => (props.thread.archived ? t("thread.unarchive") : t("more.archive"));
  return (
    <>
      <IconButton
        icon={props.thread.pinned ? "unpin" : "pin"}
        size={24}
        label={pinLabel()}
        tooltip={<Tip label={pinLabel()} placement="top" />}
        onPress={() => togglePin(props.thread)}
        testID={`thread-pin-${props.thread.threadId}`}
      />
      <IconButton
        icon={props.thread.archived ? "unarchive" : "archive"}
        size={24}
        label={archiveLabel()}
        tooltip={<Tip label={archiveLabel()} placement="top" />}
        onPress={() => toggleArchive(props.thread)}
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
  const kind = () => agents().find((agent) => agent.agentId === props.thread.agentId)?.kind ?? props.thread.agentId;
  return (
    <If when={state() !== "attention"} else={<StatusGlyph state="attention" testID={`glyph-${props.thread.threadId}`} />}>
      <AgentLogo kind={kind()} mono={markTone(state())} pulse={state() === "working"} testID={`glyph-${props.thread.threadId}`} />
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

export function ThreadRow(props: { thread: ThreadView; nested?: boolean; subthreads?: ThreadView[] }) {
  const child = () => props.thread.parentThreadId != null;
  const foldable = () => !child() && (props.subthreads?.length ?? 0) > 0;
  const folded = () => foldable() && isFolded(props.thread.threadId);
  const state = () => leadingState(rowState(props.thread), folded() ? hiddenUrgency(props.subthreads ?? []) : null);
  const menuOpen = signal(false);
  const cardOpen = signal(false);
  const live = () => source() === "live";
  const plan = () => props.thread.status === "completed" && props.thread.interactionMode === "plan" && rowState(props.thread) !== "attention";
  const row = () => (
    <ListItem
      testID={`thread-${props.thread.threadId}`}
      label={props.thread.title || t("thread.untitled")}
      tooltip={plan() ? <Tip label={t("sidebar.planReady")} placement="right" /> : undefined}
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
      selected={currentThreadId() === props.thread.threadId || activeSideChat()?.threadId === props.thread.threadId}
      leading={
        <View class="w-4 shrink-0 items-center">
          <If when={!child()} else={<ChildMark thread={props.thread} />}>
            <StatusGlyph plan={plan() && state() === rowState(props.thread)} state={state()} testID={`glyph-${props.thread.threadId}`} />
          </If>
        </View>
      }
      disclosure={
        foldable()
          ? {
              open: !folded(),
              label: folded() ? t("sidebar.expandChildren") : t("sidebar.collapseChildren"),
              testID: `thread-fold-${props.thread.threadId}`,
              onToggle: () => toggleFolded(props.thread.threadId),
            }
          : undefined
      }
      actions={isNarrow() ? <NarrowActions thread={props.thread} foldable={foldable()} /> : live() ? <HoverActions thread={props.thread} /> : undefined}
      trailing={
        <View class="flex-row items-center gap-1.5">
          <If when={props.thread.worktreePath}>
            {(path) => <View testID={`thread-worktree-${props.thread.threadId}`} tooltip={<Tip label={t("sidebar.checkoutLocation", { checkout: checkoutLabel(props.thread), path: shortPath(path()) })} placement="right" />}>
              <Icon name="branch" size={14} tone={props.thread.worktreeRecovery ? "2" : "4"} />
            </View>}
          </If>
          <Txt size="small" tone="4" tabular>{formatAge(props.thread.updatedAt, Date.now(), true)}</Txt>
        </View>
      }
      onPress={() => {
        cardOpen.set(false);
        const parentId = props.thread.parentThreadId;
        const parent = parentId ? threads().find((candidate) => candidate.threadId === parentId && candidate.envId === props.thread.envId) : undefined;
        if (parent) {
          openSideChat(props.thread.threadId, props.thread.envId, parent.threadId);
          if (currentThreadId() !== parent.threadId) openThread(parent.threadId, parent.envId);
        } else {
          openThread(props.thread.threadId, props.thread.envId);
        }
        setDrawerOpen(false);
      }}
    />
  );
  return (
    <If when={!isNarrow()} else={row()}>
      <ContextMenu
        onOpenChange={(open) => {
          menuOpen.set(open);
          if (open) cardOpen.set(false);
        }}
        trigger={
          <HoverCard open={cardOpen() && !menuOpen()} onOpenChange={(open) => cardOpen.set(open)} trigger={row()}>
            <ThreadCard thread={props.thread} />
          </HoverCard>
        }
      >
        <ThreadMenu thread={props.thread} renameIn="row" foldable={foldable()} />
      </ContextMenu>
    </If>
  );
}

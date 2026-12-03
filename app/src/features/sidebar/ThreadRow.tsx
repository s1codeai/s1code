import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatAge } from "../../i18n/format";
import { currentThreadId, environmentOf, openThread, projectOf, source, threads, type ThreadView } from "../../store/client";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { InlineInput } from "../../ui/InlineInput";
import { isNarrow } from "../../ui/layout";
import { ListItem } from "../../ui/ListItem";
import { ContextMenu, HoverCard, Menu, MenuIconTrigger } from "../../ui/Menu";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { agentName, environmentName, shortPath } from "../shell/names";
import { activeSideChat, isRenaming, openSideChat, setDrawerOpen } from "../shell/state";
import { finishThreadRename, threadKey, toggleArchive, togglePin } from "./actions";
import { StatusGlyph } from "./StatusGlyph";
import { ThreadMenu } from "./ThreadMenu";
import { rowState } from "./view";

function ThreadCard(props: { thread: ThreadView }) {
  const project = () => projectOf(props.thread);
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
            {shortPath(project()?.workspaceRoot ?? "")}
          </Txt>
          <Txt size="small" tone="3" lines={1}>
            {t("sidebar.threadSource", { agent: agentName(props.thread.agentId), env: environmentName(environmentOf(props.thread.envId)) })}
          </Txt>
        </View>
      </View>
    </>
  );
}

function HoverActions(props: { thread: ThreadView }) {
  const pinLabel = () => (props.thread.pinned ? t("thread.unpin") : t("thread.pin"));
  const archiveLabel = () => (props.thread.archived ? t("thread.unarchive") : t("more.archive"));
  return (
    <>
      <IconButton
        icon={props.thread.pinned ? "pin-off" : "pin"}
        size={24}
        iconSize={14}
        label={pinLabel()}
        tooltip={<Tip label={pinLabel()} placement="top" />}
        onPress={() => togglePin(props.thread)}
        testID={`thread-pin-${props.thread.threadId}`}
      />
      <IconButton
        icon={props.thread.archived ? "unarchive" : "archive"}
        size={24}
        iconSize={14}
        label={archiveLabel()}
        tooltip={<Tip label={archiveLabel()} placement="top" />}
        onPress={() => toggleArchive(props.thread)}
        testID={`thread-archive-${props.thread.threadId}`}
      />
    </>
  );
}

function NarrowActions(props: { thread: ThreadView }) {
  return (
    <Menu
      label={t("thread.more")}
      width="narrow"
      trigger={<MenuIconTrigger icon="more" size={24} iconSize={14} variant="row" testID={`thread-more-${props.thread.threadId}`} />}
    >
      <ThreadMenu thread={props.thread} renameIn="row" />
    </Menu>
  );
}

export function withChildren(roots: ThreadView[], all: ThreadView[]): ThreadView[] {
  return roots.flatMap((root) => [root, ...all.filter((thread) => thread.parentThreadId === root.threadId && thread.creationSource !== "sideChat")]);
}

export function ThreadRow(props: { thread: ThreadView; nested?: boolean }) {
  const child = () => props.thread.parentThreadId != null;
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
          <StatusGlyph plan={plan()} state={rowState(props.thread)} testID={`glyph-${props.thread.threadId}`} />
        </View>
      }
      actions={isNarrow() ? <NarrowActions thread={props.thread} /> : live() ? <HoverActions thread={props.thread} /> : undefined}
      trailing={
        <Txt size="small" tone="4" tabular>
          {formatAge(props.thread.updatedAt, Date.now(), true)}
        </Txt>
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
        <ThreadMenu thread={props.thread} renameIn="row" />
      </ContextMenu>
    </If>
  );
}

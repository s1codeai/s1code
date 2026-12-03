import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatAge } from "../../i18n/format";
import { currentThreadId, openThread, projectOf, projects, source, startNewThread, threads, type ThreadView } from "../../store/client";
import { CommandPalette, type CommandEntry, type CommandItem } from "../../ui/CommandPalette";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { isNarrow } from "../../ui/layout";
import { Kbd } from "../../ui/Kbd";
import { Txt } from "../../ui/Txt";
import { pickProject } from "../newthread/actions";
import { agentName } from "../shell/names";
import { openSideChat, searchOpen, setSearchOpen, setSettingsOpen, setWorkbenchLayout, workbenchLayout } from "../shell/state";

const query = signal("");

export function openSearch() {
  query.set("");
  setSearchOpen(true);
}

export function toggleSearch() {
  if (searchOpen()) setSearchOpen(false);
  else openSearch();
}

function threadOf(id: string): ThreadView | undefined {
  return threads().find((thread) => `thread:${thread.threadId}` === id);
}

function items(): CommandItem[] {
  const live = source() === "live";
  const chats = threads().map((thread) => ({
    id: `thread:${thread.threadId}`,
    label: thread.title || t("thread.untitled"),
    keywords: [agentName(thread.agentId), projectOf(thread)?.name ?? ""],
    group: t("search.chats"),
  }));
  const workspaces = projects().map((project) => ({
    id: `workspace:${project.projectId}`,
    label: t("sidebar.newChatIn", { name: project.name }),
    keywords: [project.name, project.workspaceRoot],
    group: t("search.workspaces"),
    disabled: source() === "pending",
  }));
  const actions = [
    { id: "action:new", label: t("nav.newChat"), group: t("search.actions"), shortcut: "mod+n", disabled: source() === "pending" },
    { id: "action:open", label: t("sidebar.openWorkspace"), group: t("search.actions"), disabled: !live },
    { id: "action:settings", label: t("nav.settings"), group: t("search.actions") },
    ...(currentThreadId() === null
      ? []
      : [
          {
            id: "action:layout-conversation",
            label: t("layout.conversation"),
            group: t("search.layout"),
            disabled: workbenchLayout() === "conversation",
          },
          ...(isNarrow()
            ? []
            : [
                {
                  id: "action:layout-split",
                  label: t("layout.split"),
                  group: t("search.layout"),
                  shortcut: "mod+shift+b",
                  disabled: workbenchLayout() === "split",
                },
              ]),
          {
            id: "action:layout-workbench",
            label: t("layout.workbench"),
            group: t("search.layout"),
            disabled: workbenchLayout() === "workbench",
          },
        ]),
  ];
  return [...chats, ...workspaces, ...actions];
}

function iconOf(id: string): IconName {
  if (id.startsWith("thread:")) return "compose";
  if (id.startsWith("workspace:")) return "folder";
  if (id.startsWith("action:layout-")) return "panel";
  if (id === "action:new") return "plus";
  if (id === "action:open") return "folder-plus";
  return "sliders";
}

function run(id: string) {
  setSearchOpen(false);
  const thread = threadOf(id);
  if (thread) {
    const parent = thread.parentThreadId
      ? threads().find((candidate) => candidate.threadId === thread.parentThreadId && candidate.envId === thread.envId)
      : undefined;
    if (parent) {
      openSideChat(thread.threadId, thread.envId, parent.threadId);
      if (currentThreadId() !== parent.threadId) openThread(parent.threadId, parent.envId);
    } else {
      openThread(thread.threadId, thread.envId);
    }
  } else if (id.startsWith("workspace:")) startNewThread(id.slice("workspace:".length));
  else if (id === "action:new") startNewThread();
  else if (id === "action:open") pickProject();
  else if (id === "action:settings") setSettingsOpen(true);
  else if (id === "action:layout-conversation") setWorkbenchLayout("conversation");
  else if (id === "action:layout-split") setWorkbenchLayout("split");
  else if (id === "action:layout-workbench") setWorkbenchLayout("workbench");
}

function Row(props: { entry: CommandEntry }) {
  const thread = () => threadOf(props.entry.id);
  return (
    <View class="h-8 w-full flex-row items-center gap-2">
      <Icon name={iconOf(props.entry.id)} tone="3" />
      <Txt grow lines={1}>
        {props.entry.label}
      </Txt>
      <If when={thread()}>
        {(found) => (
          <Txt size="small" tone="4" tabular>
            {formatAge(found().updatedAt, Date.now())}
          </Txt>
        )}
      </If>
      <If when={props.entry.shortcut}>{(keys) => <Kbd keys={keys()} />}</If>
    </View>
  );
}

export function SearchPalette() {
  return (
    <CommandPalette
      testID="search-dialog"
      listTestID="search-command"
      open={searchOpen()}
      items={items()}
      query={query()}
      placeholder={t("search.placeholder")}
      accessibilityLabel={t("nav.search")}
      empty={<Txt tone="3">{t("search.empty")}</Txt>}
      renderItem={(entry) => <Row entry={entry} />}
      onOpenChange={setSearchOpen}
      onQueryChange={(value) => query.set(value)}
      onSelect={run}
    />
  );
}

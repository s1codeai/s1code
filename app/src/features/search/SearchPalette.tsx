import { signal, View } from "nsh";
import { Command, Dialog as BaseDialog, type CommandEntry, type CommandItem } from "nsh/base";
import { t } from "nsh/i18n";
import { formatAge } from "../../i18n/format";
import { openThread, projects, source, startNewThread, threads, type ThreadView } from "../../store/client";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { Txt } from "../../ui/Txt";
import { pickProject } from "../newthread/actions";
import { searchOpen, setSearchOpen, setSettingsOpen } from "../shell/state";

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
    label: thread.title,
    keywords: [thread.agentId, projects().find((project) => project.projectId === thread.projectId)?.name ?? ""],
    group: t("search.chats"),
  }));
  const workspaces = projects().map((project) => ({
    id: `workspace:${project.projectId}`,
    label: t("sidebar.newChatIn", { name: project.name }),
    keywords: [project.name, project.workspaceRoot],
    group: t("search.workspaces"),
    disabled: !live,
  }));
  const actions = [
    { id: "action:new", label: t("nav.newChat"), group: t("search.actions"), shortcut: "mod+n", disabled: !live },
    { id: "action:open", label: t("sidebar.openWorkspace"), group: t("search.actions"), disabled: !live },
    { id: "action:settings", label: t("nav.settings"), group: t("search.actions") },
  ];
  return [...chats, ...workspaces, ...actions];
}

function iconOf(id: string): IconName {
  if (id.startsWith("thread:")) return "compose";
  if (id.startsWith("workspace:")) return "folder";
  if (id === "action:new") return "plus";
  if (id === "action:open") return "folder-plus";
  return "sliders";
}

function run(id: string) {
  setSearchOpen(false);
  const thread = threadOf(id);
  if (thread) openThread(thread.threadId, thread.envId);
  else if (id.startsWith("workspace:")) startNewThread(id.slice("workspace:".length));
  else if (id === "action:new") startNewThread();
  else if (id === "action:open") pickProject();
  else if (id === "action:settings") setSettingsOpen(true);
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
      <If when={props.entry.shortcutLabel}>
        {(keys) => (
          <Txt size="small" tone="4">
            {keys()}
          </Txt>
        )}
      </If>
    </View>
  );
}

export function SearchPalette() {
  return (
    <BaseDialog
      testID="search-dialog"
      open={searchOpen()}
      animation="fade"
      accessibilityLabel={t("nav.search")}
      onOpenChange={(event) => setSearchOpen(event.open)}
      class="mx-auto mt-[14%] mb-auto w-[520px] max-w-[92%] overflow-hidden rounded-(--radius-menu) border border-line-1 bg-raised shadow-xl"
      backdropClass="bg-scrim"
    >
      <Command
        testID="search-command"
        items={items()}
        query={query()}
        autoFocus
        separator={false}
        placeholder={t("search.placeholder")}
        accessibilityLabel={t("nav.search")}
        searchBarClass="h-11 flex-row items-center gap-2 border-b border-line-1 px-3.5"
        searchClass="flex-1 text-[14px] leading-5 text-fg-1 placeholder:text-fg-4 caret-fg-1"
        listClass="max-h-[344px] p-[5px]"
        itemClass="rounded-(--radius-row) px-2 focus:bg-surface-2 disabled:opacity-40"
        groupClass="px-2 pt-2.5 pb-1 text-[12px] leading-[18px] text-fg-3"
        searchPrefix={<Icon name="search" tone="3" />}
        empty={
          <View class="items-center py-7">
            <Txt tone="3">{t("search.empty")}</Txt>
          </View>
        }
        renderItem={(entry) => <Row entry={entry} />}
        onQueryChange={(event) => query.set(event.query)}
        onSelect={(event) => run(event.id)}
        onCancel={() => setSearchOpen(false)}
      />
    </BaseDialog>
  );
}

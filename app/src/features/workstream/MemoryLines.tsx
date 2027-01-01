import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatAge, formatDay, joinDots, tn } from "../../i18n/format";
import { reportAsync } from "../../shared/feedback";
import { isOnline } from "../../store/session";
import type { MemoryBy, MemoryEntryView, ThreadView } from "../../store/types";
import { forgetMemory, workstreamBook } from "../../store/workstreams";
import { Button } from "../../ui/Button";
import { ControlRow } from "../../ui/ControlRow";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { PageTabs } from "../../ui/PageTabs";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
import { sidebarNow } from "../sidebar/view";
import { memoryItem } from "./items";
import { memoryLines } from "./memory";
import { Empty, Filtered, PaneScroll, Waiting } from "./parts";
import { Stage } from "./Stage";
import { startTalk, talkAbout } from "./talk";
import type { MemoryShown } from "./viewer";

const shownLabels: Record<MemoryShown, () => string> = {
  all: () => t("memory.all"),
  yours: () => t("memory.yours"),
  learned: () => t("memory.learned"),
};
const shownOrder: MemoryShown[] = ["all", "yours", "learned"];

const emptyHints: Record<MemoryShown, () => string> = {
  all: () => t("workstream.noMemory"),
  yours: () => t("memory.yoursEmpty"),
  learned: () => t("memory.learnedEmpty"),
};

const markOf: Record<MemoryBy, (entry: MemoryEntryView) => IconName> = {
  you: () => "person",
  votes: (entry) => (entry.evidence.at(-1)?.vote === "down" ? "thumb-down" : "thumb-up"),
  chat: () => "chat",
};

const sources: Record<MemoryBy, (entry: MemoryEntryView) => string> = {
  you: () => t("memory.by.you"),
  votes: (entry) => (entry.told ? t("memory.by.told") : tn("memory.by.votes", entry.evidence.length)),
  chat: (entry) => (entry.from ? t("thread.quoted", { title: entry.from }) : ""),
};

function Line(props: { project: ThreadView; entry: MemoryEntryView; open: boolean; onOpen: () => void }) {
  const online = () => isOnline(props.project.envId);
  const detail = () => joinDots([props.entry.day ? formatDay(props.entry.day, sidebarNow()) : "", sources[props.entry.by](props.entry)].filter(Boolean));
  return (
    <View class="border-b border-line-1" testID="memory-line">
      <Pressable shape="band" label={props.entry.text} expanded={props.open} testID="memory-line-open" onPress={props.onOpen}>
        <View class="flex-row gap-3 px-4 py-2.5">
          <View class="h-5 w-4 shrink-0 items-center justify-center"><Icon name={markOf[props.entry.by](props.entry)} tone="3" /></View>
          <View class="min-w-0 flex-1 gap-0.5">
            <Txt size="step">{props.entry.text}</Txt>
            <If when={detail()}><Txt size="small" tone="4" lines={1}>{detail()}</Txt></If>
          </View>
        </View>
      </Pressable>
      <If when={props.open}>
        <View class="pb-3 pl-11 pr-4">
          <Each of={props.entry.evidence} key={(post) => post.postId}>
            {(post) => (
              <View class="h-7 flex-row items-center gap-2">
                <Icon name={post().vote === "up" ? "thumb-up" : "thumb-down"} size={14} tone="4" />
                <Txt size="small" tone="3" lines={1} grow>{post().title}</Txt>
                <Txt size="small" tone="4" tabular>{formatAge(post().at, sidebarNow(), "narrow")}</Txt>
              </View>
            )}
          </Each>
          <ControlRow height={24} place="blockStart" spacing="buttons">
            <Button label={t("talk.change")} testID="memory-talk" onPress={() => talkAbout(props.project, memoryItem(props.entry))} />
            <Button label={t("memory.forget")} disabled={!online()} testID="memory-forget" onPress={() => void reportAsync(forgetMemory(props.project, props.entry.text))} />
          </ControlRow>
        </View>
      </If>
    </View>
  );
}

export function MemoryLinesPage(props: { project: ThreadView; text?: string; shown?: MemoryShown }) {
  const book = workstreamBook(() => props.project);
  const shown = signal<MemoryShown>(props.shown ?? "all");
  const open = signal(props.text ?? null);
  const lines = () => memoryLines(book().entries, shown(), props.text);
  return (
    <Stage project={props.project} testID="project-memory-lines" title={t("workstream.page.memory")} icon={<Icon name="history" tone="2" />}
      actions={<Button icon="plus" quiet="3" label={t("memory.new")} testID="memory-new" onPress={() => startTalk(props.project, "memory")} />}>
      <PaneScroll project={props.project}>
        <View class="h-12 shrink-0 flex-row items-center px-2">
          <PageTabs variant="pill" label={t("workstream.page.memory")} value={shown()} options={shownOrder.map((value) => ({ value, label: shownLabels[value](), testID: `memory-shown-${value}` }))}
            onChange={(value) => shown.set(value)} />
        </View>
        <Waiting loaded={book().contentsLoaded} error={book().error}>
          <Filtered value={shown()} order={shownOrder} class="flex-1 pb-6">
            {(kind) => (
              <If when={lines().length > 0} else={<Empty title={t("memory.empty")} text={emptyHints[kind]()} testID="memory-empty" />}>
                <Each of={lines()} key={(entry) => `${entry.topic ?? ""}\n${entry.text}`}>
                  {(entry) => <Line project={props.project} entry={entry()} open={open() === entry().text} onOpen={() => open.set(open() === entry().text ? null : entry().text)} />}
                </Each>
              </If>
            )}
          </Filtered>
        </Waiting>
      </PaneScroll>
    </Stage>
  );
}

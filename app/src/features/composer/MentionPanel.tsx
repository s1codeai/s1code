import { reviewContextLabel, terminalContextLabel } from "./contextLabel";
import { ResultChip } from "./ResultChip";
import { invocationKind, messageSegments } from "./richDraft";
import { computed, effect, List, type ListRef, View, windowSize } from "nsh";
import { t } from "nsh/i18n";
import { agentOf } from "../../store/session";
import { AgentLogo } from "../../ui/AgentLogo";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { FileIcon } from "../../ui/FileIcon";
import { Mention, type MentionKind } from "../../ui/Mention";
import { isNarrow } from "../../ui/layout";
import { ListItem } from "../../ui/ListItem";
import { suggestList } from "../../ui/styles";
import { rowGap } from "../../ui/menuLevel";
import { Txt } from "../../ui/Txt";
import { composerDrafts } from "../../store/threads";
import type { ProjectItemKind } from "../../store/types";
import type { ProjectPart, Suggestion } from "./mentions";
import { scrollbarTheme } from "../../ui/scrollbar";
import { SkeletonRows } from "../../ui/Skeleton";

type Group = Exclude<Suggestion["kind"], "item" | "start"> | ProjectPart | "brief";

const looks: Record<Group, { heading: () => string; icon?: IconName }> = {
  model: { heading: () => t("composer.mentionModels") },
  machine: { heading: () => t("composer.mentionMachines"), icon: "laptop" },
  thread: { heading: () => t("composer.mentionThreads"), icon: "chat" },
  file: { heading: () => t("composer.mentionFiles") },
  command: { heading: () => t("composer.commands"), icon: "terminal" },
  skill: { heading: () => t("composer.skills"), icon: "zap" },
  part: { heading: () => t("talk.inProject") },
  attach: { heading: () => t("composer.add"), icon: "file" },
  post: { heading: () => t("workstream.tab.feed"), icon: "plan" },
  chat: { heading: () => t("workstream.tab.chats"), icon: "chat" },
  memory: { heading: () => t("workstream.page.memory"), icon: "history" },
  watch: { heading: () => t("watch.title"), icon: "bell" },
  routine: { heading: () => t("workstream.routines"), icon: "play" },
  shelf: { heading: () => t("workstream.tab.files"), icon: "folder" },
  task: { heading: () => t("workstream.tab.tasks"), icon: "check-circle" },
  brief: { heading: () => t("talk.inProject"), icon: "details" },
};

function groupOf(entry: Suggestion): Group {
  if (entry.kind === "start") return entry.group === "brief" ? "part" : entry.group;
  if (entry.kind === "item") return entry.group;
  return entry.kind === "thread" && entry.group ? entry.group : entry.kind;
}

function iconOf(entry: Suggestion): IconName | undefined {
  if (entry.kind === "start") return entry.group === "brief" ? looks.brief.icon : "plus";
  if (entry.kind === "item" && entry.group === "shelf") return undefined;
  return looks[entry.kind === "part" ? entry.part : groupOf(entry)].icon;
}

const filePathOf = (entry: Suggestion) => (entry.kind === "file" || (entry.kind === "item" && entry.group === "shelf") ? entry.label : undefined);

function modelKind(entry: Suggestion) {
  return entry.kind === "model" ? entry.agentKind : undefined;
}

const AWAITED_ROWS = 4;
const HEADING = 24;

export function MentionList(props: { width: number; tall?: boolean; suggestions: Suggestion[]; awaited?: "command" | "file"; highlighted: number; onHighlight: (index: number) => void; onChoose: (suggestion: Suggestion) => void }) {
  let list: ListRef | undefined;
  let pointed: number | undefined;
  const groups = computed(() => {
    const first = new Map<Group, string>();
    for (const entry of props.suggestions) if (!first.has(groupOf(entry))) first.set(groupOf(entry), entry.key);
    return first;
  });
  const rowHeight = () => (isNarrow() ? 44 : 28) + rowGap;
  const awaitedHeight = () => props.awaited ? AWAITED_ROWS * rowHeight() + (groups().has(props.awaited) ? 0 : HEADING) : 0;
  const height = () => props.suggestions.length * rowHeight() + groups().size * HEADING + awaitedHeight() + 6;
  effect(() => {
    const index = props.highlighted;
    if (index === pointed) return;
    pointed = undefined;
    if (index >= 0) list?.scrollToIndex({ index, viewPosition: 0.5, animated: false });
  });
  const point = (key: string) => {
    const index = props.suggestions.findIndex((entry) => entry.key === key);
    if (index < 0 || index === props.highlighted) return;
    pointed = index;
    props.onHighlight(index);
  };
  return (
    <View testID="mention-list" class={suggestList} style={{ width: Math.min(props.width, 480), height: Math.min(windowSize().height * (props.tall ? 0.42 : 0.32), height()) }}>
      <List scrollbar={scrollbarTheme} smoothWheel each={props.suggestions} keyExtractor={(entry) => entry.key} estimatedItemSize={rowHeight()} ref={(ref) => { list = ref; }} class="flex-1"
        footer={
          <If when={props.awaited}>
            {(group) => (
              <View>
                <If when={!groups().has(group())}>
                  <View class="h-6 justify-center px-2"><Txt tone="3" size="small">{looks[group()].heading()}</Txt></View>
                </If>
                <SkeletonRows look="menu" count={AWAITED_ROWS} label={looks[group()].heading()} testID="mention-loading" />
              </View>
            )}
          </If>
        }>
        {(entry) => (
          <View class="py-px" onMouseMove={() => point(entry().key)}>
            <If when={groups().get(groupOf(entry())) === entry().key}>
              <View class="h-6 justify-center px-2"><Txt tone="3" size="small">{looks[groupOf(entry())].heading()}</Txt></View>
            </If>
            <ListItem
              testID={`mention-${entry().key}`}
              label={entry().label}
              lit={props.suggestions[props.highlighted]?.key === entry().key}
              focusable={false}
              icon={iconOf(entry())}
              leading={<If when={modelKind(entry())} else={<If when={filePathOf(entry())}>{(path) => <FileIcon path={path()} />}</If>}>{(kind) => <AgentLogo kind={kind()} />}</If>}
              trailing={
                <View class="flex-row items-center gap-1" style={{ maxWidth: Math.min(props.width, 480) * 0.45 }}>
                  <Txt tone="3" size="small" shrink lines={1}>{entry().detail}</Txt>
                  <If when={entry().kind === "part"}><Icon name="chevron-right" size={14} tone="4" /></If>
                </View>
              }
              onPress={() => props.onChoose(entry())}
            />
          </View>
        )}
      </List>
    </View>
  );
}

export const itemMentions: Record<ProjectItemKind, MentionKind> = { post: "post", memory: "memory", watch: "watch", routine: "routine", file: "file", task: "task" };

export function MentionChip(props: { id: string; label: string; envId: string; draftKey?: string | null }) {
  const result = () => {
    const segment = messageSegments(props.id)[0];
    return segment?.kind === "context" && segment.contextKind === "result" ? segment.contextId : undefined;
  };
  const projectItem = computed(() => {
    const segment = messageSegments(props.id)[0];
    if (segment?.kind !== "context" || segment.contextKind !== "project-item" || !props.draftKey) return undefined;
    return composerDrafts.contexts(props.draftKey).find((entry) => entry.contextId === segment.contextId)?.projectItem ?? undefined;
  });
  const terminal = () => props.id.includes("](s1-context://v1/terminal/");
  const review = () => props.id.includes("](s1-context://v1/review-comment/");
  const file = () => props.id.includes("](./") || /^\[.*\]\(s1-context:\/\/v1\/(?:mention|review-comment)\//.test(props.id);
  const model = () => /^model:([^\s/]+)\/(\S+)$/.exec(props.id);
  const agent = () => {
    const match = model();
    return match ? agentOf(match[1], props.envId) : undefined;
  };
  const kind = (): MentionKind => {
    const invocation = invocationKind(props.id);
    if (invocation) return invocation;
    if (model()) return "model";
    const kept = projectItem();
    if (kept) return itemMentions[kept];
    if (props.id.includes("](s1-context://v1/environment/")) return "machine";
    if (review()) return "diff";
    if (props.id.includes("](s1-context://v1/browser/")) return "html";
    if (props.id.startsWith("[#")) return "pullRequest";
    if (terminal()) return "terminal";
    return file() ? "file" : "thread";
  };
  const label = () => {
    if (terminal()) return terminalContextLabel(props.label);
    return review() ? reviewContextLabel(props.label) : props.label;
  };
  return (
    <If when={result()} else={
      <Mention testID={`mention-chip-${props.id}`} kind={kind()} agentKind={agent()?.kind} label={label()} place="composer" />
    }>
      {id => <ResultChip label={props.label} contextId={id()} draftKey={props.draftKey} />}
    </If>
  );
}

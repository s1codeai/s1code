import { reviewContextLabel, terminalContextLabel } from "./contextLabel";
import { ResultChip } from "./ResultChip";
import { invocationKind, messageSegments } from "./richDraft";
import { computed, effect, List, type ListRef, View, windowSize } from "nsh";
import { t } from "nsh/i18n";
import { agentOf } from "../../store/session";
import { AgentLogo } from "../../ui/AgentLogo";
import type { IconName } from "../../ui/icons";
import { FileIcon } from "../../ui/FileIcon";
import { Mention, type MentionKind } from "../../ui/Mention";
import { isNarrow } from "../../ui/layout";
import { ListItem } from "../../ui/ListItem";
import { Txt } from "../../ui/Txt";
import type { Suggestion } from "./mentions";
import { scrollbarTheme } from "../../ui/scrollbar";

const kinds: Record<Suggestion["kind"], { heading: () => string; icon?: IconName }> = {
  model: { heading: () => t("composer.mentionModels") },
  machine: { heading: () => t("composer.mentionMachines"), icon: "laptop" },
  thread: { heading: () => t("composer.mentionThreads"), icon: "chat" },
  file: { heading: () => t("composer.mentionFiles") },
  command: { heading: () => t("composer.commands"), icon: "terminal" },
  skill: { heading: () => t("composer.skills"), icon: "zap" },
};

function modelKind(entry: Suggestion) {
  return entry.kind === "model" ? entry.agentKind : undefined;
}

export function MentionList(props: { width: number; suggestions: Suggestion[]; highlighted: number; onChoose: (suggestion: Suggestion) => void }) {
  let list: ListRef | undefined;
  const groups = computed(() => {
    const first = new Map<Suggestion["kind"], string>();
    for (const entry of props.suggestions) if (!first.has(entry.kind)) first.set(entry.kind, entry.key);
    return first;
  });
  const rowHeight = () => isNarrow() ? 44 : 28;
  effect(() => {
    const index = props.highlighted;
    if (index >= 0) list?.scrollToIndex({ index, viewPosition: 0.5, animated: false });
  });
  return (
    <View testID="mention-list" class="p-1" style={{ width: Math.min(props.width, 480), height: Math.min(windowSize().height * 0.32, props.suggestions.length * rowHeight() + groups().size * 24 + 8) }}>
      <List scrollbar={scrollbarTheme} smoothWheel each={props.suggestions} keyExtractor={(entry) => entry.key} estimatedItemSize={rowHeight()} ref={(ref) => { list = ref; }} class="flex-1">
        {(entry) => (
          <View>
            <If when={groups().get(entry().kind) === entry().key}>
              <View class="h-6 justify-center px-2"><Txt tone="3" size="small">{kinds[entry().kind].heading()}</Txt></View>
            </If>
            <ListItem
              reference
              testID={`mention-${entry().key}`}
              label={entry().label}
              selected={props.suggestions[props.highlighted]?.key === entry().key}
              focusable={false}
              icon={kinds[entry().kind].icon}
              leading={<If when={modelKind(entry())} else={<If when={entry().kind === "file"}><FileIcon path={entry().label} /></If>}>{(kind) => <AgentLogo kind={kind()} />}</If>}
              trailing={
                <View style={{ maxWidth: Math.min(props.width, 480) * 0.45 }}>
                  <Txt tone="3" size="small" shrink lines={1}>{entry().detail}</Txt>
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

export function MentionChip(props: { id: string; label: string; envId: string }) {
  const result = () => {
    const segment = messageSegments(props.id)[0];
    return segment?.kind === "context" && segment.contextKind === "result" ? segment.contextId : undefined;
  };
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
      {id => <ResultChip label={props.label} contextId={id()} />}
    </If>
  );
}

import { reviewContextLabel, terminalContextLabel } from "./contextLabel";
import { effect, List, type ListRef, View, windowSize } from "nsh";
import { t } from "nsh/i18n";
import { agents } from "../../store/client";
import { AgentLogo } from "../../ui/AgentLogo";
import { Mention } from "../../ui/Mention";
import { isNarrow } from "../../ui/layout";
import { ListItem } from "../../ui/ListItem";
import { Txt } from "../../ui/Txt";
import type { Suggestion } from "./mentions";

const headings = {
  model: () => t("composer.mentionModels"),
  thread: () => t("composer.mentionThreads"),
  file: () => t("composer.mentionFiles"),
  command: () => t("composer.commands"),
  skill: () => t("composer.skills"),
};

function modelKind(entry: Suggestion) {
  return entry.kind === "model" ? entry.agentKind : undefined;
}

export function MentionList(props: { width: number; suggestions: Suggestion[]; highlighted: number; onChoose: (suggestion: Suggestion) => void }) {
  let list: ListRef | undefined;
  const groups = () => new Set(props.suggestions.map((entry) => entry.kind)).size;
  const rowHeight = () => isNarrow() ? 44 : 28;
  effect(() => {
    const index = props.highlighted;
    if (index >= 0) list?.scrollToIndex({ index, viewPosition: 0.5, animated: false });
  });
  return (
    <View testID="mention-list" class="p-1" style={{ width: Math.min(props.width, 480), height: Math.min(windowSize().height * 0.32, props.suggestions.length * rowHeight() + groups() * 24 + 8) }}>
      <List each={props.suggestions} keyExtractor={(entry) => entry.key} estimatedItemSize={rowHeight()} ref={(ref) => { list = ref; }} class="flex-1">
        {(entry) => (
          <View>
            <If when={props.suggestions.find((item) => item.kind === entry().kind)?.key === entry().key}>
              <View class="h-6 justify-center px-2"><Txt tone="3" size="small">{headings[entry().kind]()}</Txt></View>
            </If>
            <ListItem
              testID={`mention-${entry().key}`}
              label={entry().label}
              selected={props.suggestions[props.highlighted]?.key === entry().key}
              icon={entry().kind === "thread" ? "chat" : entry().kind === "command" ? "terminal" : entry().kind === "skill" ? "zap" : entry().kind === "model" ? undefined : "file"}
              leading={<If when={modelKind(entry())}>{(kind) => <AgentLogo kind={kind()} />}</If>}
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

export function MentionChip(props: { id: string; label: string }) {
  const terminal = () => props.id.includes("](s1-context://v1/terminal/");
  const review = () => props.id.includes("](s1-context://v1/review-comment/");
  const file = () => /^\[.*\]\(s1-context:\/\/v1\/(?:mention|review-comment)\//.test(props.id);
  const model = () => /^model:([^\s/]+)\/(\S+)$/.exec(props.id);
  const agent = () => {
    const match = model();
    return match ? agents().find((candidate) => candidate.agentId === match[1]) : undefined;
  };
  return (
    <Mention
      testID={`mention-chip-${props.id}`}
      kind={model() ? "model" : terminal() ? "terminal" : file() ? "file" : "thread"}
      agentKind={agent()?.kind}
      label={terminal() ? terminalContextLabel(props.label) : review() ? reviewContextLabel(props.label) : props.label}
      place="composer"
    />
  );
}

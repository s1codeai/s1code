import { View } from "nsh";
import { t } from "nsh/i18n";
import { agents } from "../../store/client";
import { AgentLogo } from "../../ui/AgentLogo";
import { Mention } from "../../ui/Mention";
import { ListItem } from "../../ui/ListItem";
import { Txt } from "../../ui/Txt";
import type { Suggestion } from "./mentions";

export function MentionList(props: { suggestions: Suggestion[]; highlighted: number; onChoose: (suggestion: Suggestion) => void }) {
  const models = () => props.suggestions.filter((entry) => entry.kind === "model");
  const threads = () => props.suggestions.filter((entry) => entry.kind === "thread");
  const row = (entry: Suggestion) => (
    <ListItem
      testID={`mention-${entry.key}`}
      label={entry.label}
      selected={props.suggestions.indexOf(entry) === props.highlighted}
      leading={entry.kind === "model" ? <AgentLogo kind={entry.agentKind} size={14} /> : undefined}
      trailing={<Txt tone="3">{entry.detail}</Txt>}
      onPress={() => props.onChoose(entry)}
    />
  );
  return (
    <View testID="mention-list" class="w-full gap-0.5 rounded-(--radius-menu) border border-line-2 bg-raised p-1">
      <If when={models().length > 0}>
        <View class="px-2 pt-1">
          <Txt tone="3" size="small">
            {t("composer.mentionModels")}
          </Txt>
        </View>
        <Each of={models()} key={(entry) => entry.key}>
          {(entry) => row(entry())}
        </Each>
      </If>
      <If when={threads().length > 0}>
        <View class="px-2 pt-1">
          <Txt tone="3" size="small">
            {t("composer.mentionThreads")}
          </Txt>
        </View>
        <Each of={threads()} key={(entry) => entry.key}>
          {(entry) => row(entry())}
        </Each>
      </If>
    </View>
  );
}

export function MentionChip(props: { id: string; label: string }) {
  const model = () => /^model:([^\s/]+)\/(\S+)$/.exec(props.id);
  const agent = () => {
    const match = model();
    return match ? agents().find((candidate) => candidate.agentId === match[1]) : undefined;
  };
  return (
    <Mention
      testID={`mention-chip-${props.id}`}
      kind={model() ? "model" : "thread"}
      agentKind={agent()?.kind}
      label={props.label}
      place="composer"
    />
  );
}

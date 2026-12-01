import { Text, View } from "nsh";
import { t } from "nsh/i18n";
import { agents } from "../../store/client";
import { Icon } from "../../ui/Icon";
import { ListItem } from "../../ui/ListItem";
import { Txt } from "../../ui/Txt";
import { logoColor, type Suggestion } from "./mentions";

export function MentionList(props: { suggestions: Suggestion[]; highlighted: number; onChoose: (suggestion: Suggestion) => void }) {
  const models = () => props.suggestions.filter((entry) => entry.kind === "model");
  const threads = () => props.suggestions.filter((entry) => entry.kind === "thread");
  const row = (entry: Suggestion) => (
    <ListItem
      testID={`mention-${entry.key}`}
      label={entry.label}
      selected={props.suggestions.indexOf(entry) === props.highlighted}
      leading={entry.kind === "model" ? <VendorDot agentKind={entry.agentKind} /> : undefined}
      trailing={<Txt tone="3">{entry.detail}</Txt>}
      onPress={() => props.onChoose(entry)}
    />
  );
  return (
    <View testID="mention-list" class="w-full gap-0.5 rounded-(--radius-panel) border border-line-2 bg-raised p-1">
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

function VendorDot(props: { agentKind: string }) {
  const color = () => logoColor(props.agentKind);
  return (
    <View
      class="size-2 rounded-full bg-fg-3"
      style={color() ? { backgroundColor: color()! } : undefined}
    />
  );
}

export function MentionChip(props: { id: string; label: string }) {
  const model = () => /^model:([^\s/]+)\/(\S+)$/.exec(props.id);
  const agent = () => {
    const match = model();
    return match ? agents().find((candidate) => candidate.agentId === match[1]) : undefined;
  };
  const color = () => logoColor(agent()?.kind ?? "");
  return (
    <View testID={`mention-chip-${props.id}`} class="mx-px flex-row items-center gap-1 rounded-md bg-surface-2 px-1.5">
      <If when={model()} else={<Icon name="chat" size={12} tone="3" />}>
        <VendorDot agentKind={agent()?.kind ?? ""} />
      </If>
      <Text class="text-[13px] leading-[20px] text-fg-1" style={color() ? { color: color()! } : undefined}>
        {props.label}
      </Text>
    </View>
  );
}

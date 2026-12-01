import { Text, View } from "nsh";
import { t } from "nsh/i18n";
import { agents } from "../../store/client";
import { Chip } from "../../ui/Button";
import { ListItem } from "../../ui/ListItem";
import { Txt } from "../../ui/Txt";
import { modelName } from "../settings/common";
import { logoColor, modelTokens, removeToken, type Suggestion } from "./mentions";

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

export function ModelChips(props: { draft: string; onChange: (text: string) => void }) {
  const tokens = () => modelTokens(props.draft);
  return (
    <If when={tokens().length > 0}>
      <View testID="model-chips" class="flex-row flex-wrap gap-1.5">
        <Each of={tokens()} key={(token) => `${token.instanceId}/${token.model}/${token.start}`}>
          {(token) => {
            const agent = () => agents().find((candidate) => candidate.agentId === token().instanceId);
            const label = () => modelName(agent(), token().model);
            const color = () => logoColor(agent()?.kind ?? "");
            return (
              <Chip
                testID={`model-chip-${token().model}`}
                accessibilityLabel={t("chip.removeModel", { model: label() })}
                onPress={() => props.onChange(removeToken(props.draft, token()))}
              >
                <VendorDot agentKind={agent()?.kind ?? ""} />
                <Text class="text-[13px] leading-[18px] text-fg-1" style={color() ? { color: color()! } : undefined}>
                  {label()}
                </Text>
              </Chip>
            );
          }}
        </Each>
      </View>
    </If>
  );
}

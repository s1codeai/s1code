import { Text, View } from "nsh";
import { AgentLogo, hasLogo } from "./AgentLogo";
import { Icon } from "./Icon";
import { isCompact } from "./layout";

export type MentionPlace = "composer" | "message";

export type MentionProps = {
  kind: "model" | "thread";
  agentKind?: string;
  label: string;
  place: MentionPlace;
  copyText?: string;
  testID?: string;
  onPress?: () => void;
};

function brand(agentKind: string | undefined): "claude" | "gemini" | "ink" {
  if (agentKind === "claude") return "claude";
  if (agentKind === "agy" || agentKind === "gemini") return "gemini";
  return "ink";
}

export function Mention(props: MentionProps) {
  const message = () => props.place === "message";
  const tint = () => (props.kind === "model" && !message() ? brand(props.agentKind) : "ink");
  return (
    <View
      testID={props.testID}
      copyText={props.copyText}
      accessibilityLabel={props.label}
      role={props.onPress ? "link" : undefined}
      onPress={props.onPress}
      class="mx-px flex-row items-center gap-1"
      classList={{ "rounded-sm hover:bg-surface-2": props.onPress !== undefined }}
    >
      <If when={props.kind === "model"} else={<Icon name="chat" size={14} tone="3" />}>
        <If when={hasLogo(props.agentKind ?? "")}>
          <AgentLogo kind={props.agentKind ?? ""} size={14} />
        </If>
      </If>
      <Text
        classList={{
          "text-[15px] leading-6": !isCompact() || !message(),
          "text-[14px] leading-[22px]": isCompact() && message(),
          underline: message(),
          "text-brand-claude": tint() === "claude",
          "text-brand-gemini": tint() === "gemini",
          "text-fg-1": tint() === "ink",
        }}
      >
        {props.label}
      </Text>
    </View>
  );
}

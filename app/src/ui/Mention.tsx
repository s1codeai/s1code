import { Text, View } from "nsh";
import { AgentLogo, hasLogo } from "./AgentLogo";
import { Icon } from "./Icon";
import { isCompact } from "./layout";
import { Tip } from "./Tip";

export type MentionPlace = "composer" | "message";
export type MentionKind = "model" | "thread" | "file" | "terminal";
export type MentionHint = { label: string; detail?: string };

export type MentionProps = {
  kind: MentionKind;
  agentKind?: string;
  label: string;
  place: MentionPlace;
  size?: "body" | "small";
  copyText?: string;
  hint?: MentionHint;
  testID?: string;
  onPress?: () => void;
};

function brand(agentKind: string | undefined): "claude" | "gemini" | "deepseek" | "ink" {
  if (agentKind === "claude") return "claude";
  if (agentKind === "agy" || agentKind === "gemini") return "gemini";
  if (agentKind === "dsh") return "deepseek";
  return "ink";
}

export function Mention(props: MentionProps) {
  const message = () => props.place === "message";
  const small = () => props.size === "small";
  const tint = () => (props.kind === "model" ? brand(props.agentKind) : "ink");
  return (
    <View
      testID={props.testID}
      copyText={props.copyText}
      accessibilityLabel={props.label}
      accessibilityDescription={props.hint?.detail}
      role={props.onPress ? "link" : undefined}
      onPress={props.onPress}
      tooltip={message() && props.hint ? <Tip label={props.hint.label} detail={props.hint.detail} placement="top" /> : undefined}
      class="group mx-px flex-row items-center gap-1"
      classList={{ "cursor-pointer": props.onPress !== undefined }}
    >
      <If when={props.kind === "model"} else={<Icon name={props.kind === "terminal" ? "terminal" : props.kind === "file" ? "file" : "chat"} size={14} tone="3" />}>
        <If when={hasLogo(props.agentKind ?? "")}>
          <AgentLogo kind={props.agentKind ?? ""} size={small() ? 12 : 14} />
        </If>
      </If>
      <Text
        classList={{
          "text-[15px] leading-6": !small() && (!isCompact() || !message()),
          "text-[14px] leading-[22px]": !small() && isCompact() && message(),
          "text-[12px] leading-[18px]": small(),
          "underline underline-offset-[3px] decoration-line-2 group-hover:decoration-current": message(),
          "text-brand-claude": tint() === "claude",
          "text-brand-gemini": tint() === "gemini",
          "text-brand-deepseek": tint() === "deepseek",
          "text-fg-1": tint() === "ink",
        }}
      >
        {props.label}
      </Text>
    </View>
  );
}

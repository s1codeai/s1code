import { Text, View } from "nsh";
import { AgentLogo, hasLogo } from "./AgentLogo";
import { FileIcon } from "./FileIcon";
import { Icon } from "./Icon";
import type { IconName } from "./icons";
import { bodyText, textTone, type Tone } from "./styles";
import { Tip } from "./Tip";

export type MentionPlace = "composer" | "message";
export type MentionKind = "model" | "thread" | "file" | "terminal" | "pullRequest" | "issue";
export type MentionState = "open" | "draft" | "merged" | "closed";
export type MentionHint = { label: string; detail?: string };

export type MentionProps = {
  kind: MentionKind;
  agentKind?: string;
  label: string;
  place: MentionPlace;
  size?: "body" | "small";
  copyText?: string;
  hint?: MentionHint;
  state?: MentionState;
  testID?: string;
  onPress?: () => void;
};

const kindIcons: Record<Exclude<MentionKind, "model">, IconName> = {
  terminal: "terminal",
  file: "file",
  thread: "chat",
  pullRequest: "pull-request",
  issue: "pending",
};

const stateLooks: Record<MentionState, { icon: IconName; tone: Tone }> = {
  open: { icon: "pull-request", tone: "success" },
  draft: { icon: "pull-request", tone: "3" },
  merged: { icon: "merged", tone: "merged" },
  closed: { icon: "pull-request", tone: "destructive" },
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
  const textSize = () => {
    if (small()) return "text-[12px] leading-[18px]";
    return message() ? bodyText() : "text-[15px] leading-6";
  };
  const look = () => (props.kind === "pullRequest" && props.state ? stateLooks[props.state] : undefined);
  const accent = (): Tone => look()?.tone ?? "link";
  const reference = () => message() && props.kind !== "model";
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
      <If when={props.kind === "model" ? undefined : props.kind} else={<If when={hasLogo(props.agentKind ?? "")}><AgentLogo kind={props.agentKind ?? ""} size={small() ? 12 : 14} /></If>}>
        {(kind) => (
          <If when={kind() === "file"} else={<Icon name={look()?.icon ?? kindIcons[kind()]} size={14} tone={reference() ? accent() : "3"} />}>
            <FileIcon path={props.label.replace(/:\d+(?::\d+)?$/, "")} size={14} />
          </If>
        )}
      </If>
      <Text
        class={reference() ? `${textSize()} ${textTone[accent()]} font-medium` : textSize()}
        classList={{
          "underline underline-offset-[3px] decoration-transparent group-hover:decoration-current": reference(),
          "underline underline-offset-[3px] decoration-line-2 group-hover:decoration-current": message() && !reference(),
          "text-brand-claude": tint() === "claude",
          "text-brand-gemini": tint() === "gemini",
          "text-brand-deepseek": tint() === "deepseek",
          "text-fg-1": tint() === "ink" && !reference(),
        }}
      >
        {props.label}
      </Text>
    </View>
  );
}

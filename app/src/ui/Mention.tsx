import { context, Image, View, type JSX, type PressEvent } from "nsh";
import { AgentLogo, hasLogo } from "./AgentLogo";
import { corner } from "./control";
import { FileIcon } from "./FileIcon";
import { Icon } from "./Icon";
import type { IconName } from "./icons";
import { focusRing, linkCursor, referenceHover, type Tone } from "./styles";
import { Tip } from "./Tip";
import { Txt, type TxtSize } from "./Txt";

export const MentionTags = context(false);

export type MentionPlace = "composer" | "message";
export type MentionKind = "model" | "machine" | "thread" | "file" | "terminal" | "pullRequest" | "issue" | "skill" | "command"
  | "code" | "table" | "diagram" | "output" | "diff" | "text" | "html" | "post" | "memory" | "watch" | "routine" | "task";
export type MentionState = "open" | "draft" | "merged" | "closed";
export type MentionHint = { label: string; detail?: string };

export type MentionProps = {
  kind: MentionKind;
  agentKind?: string;
  thumbnail?: string | null;
  leading?: JSX.Element;
  children?: JSX.Element;
  label: string;
  place: MentionPlace;
  size?: "body" | "small";
  copyText?: string;
  hint?: MentionHint;
  state?: MentionState;
  testID?: string;
  onPress?: (event: PressEvent) => void;
};

const tagLook = `gap-1 bg-surface-2 pl-1.5 pr-2 hover:bg-surface-3 ${corner.round}`;

const labelSizes: Record<MentionPlace, TxtSize> = { composer: "level", message: "nav" };

const marks: Record<MentionKind, IconName | "csv" | "drawio"> = {
  model: "model",
  thread: "chat",
  machine: "laptop",
  terminal: "terminal",
  file: "file",
  pullRequest: "pull-request",
  issue: "pending",
  skill: "zap",
  command: "terminal",
  code: "code",
  table: "csv",
  diagram: "drawio",
  output: "terminal",
  diff: "diff",
  text: "file",
  html: "web",
  post: "plan",
  memory: "history",
  watch: "bell",
  routine: "play",
  task: "check-circle",
};

const stateLooks: Record<MentionState, { icon: IconName; tone: Tone }> = {
  open: { icon: "pull-request", tone: "success" },
  draft: { icon: "pull-request", tone: "3" },
  merged: { icon: "merged", tone: "merged" },
  closed: { icon: "pull-request", tone: "destructive" },
};

const accents: Partial<Record<MentionKind, Tone>> = {
  code: "merged",
  model: "link",
  skill: "diff-orange",
  thread: "link",
  command: "3",
  diff: "success",
  html: "link",
};

function mark(props: MentionProps, tag: boolean) {
  const kind = props.kind;
  const id = `reference-icon-${kind}`;
  if (kind === "model" && props.agentKind && hasLogo(props.agentKind)) {
    return <AgentLogo kind={props.agentKind} size={14} testID={id} />;
  }
  if (props.thumbnail) {
    return <Image src={props.thumbnail} role="image" accessibilityLabel={props.label} class={`size-4 object-cover ${corner.glyph}`} />;
  }
  if (kind === "file") return <FileIcon path={props.label.replace(/:\d+(?::\d+)?$/, "")} size={14} testID={id} />;
  const icon = marks[kind];
  if (icon === "csv" || icon === "drawio") return <FileIcon glyph={icon} size={14} testID={id} />;
  const state = kind === "pullRequest" && props.state ? stateLooks[props.state] : undefined;
  return <Icon name={state?.icon ?? icon} size={14} tone={state?.tone ?? (tag ? undefined : accents[kind]) ?? "3"} testID={id} />;
}

export function Mention(props: MentionProps) {
  const tag = MentionTags();
  const label = () => props.kind === "skill" || props.kind === "command" ? props.label.replace(/^[/$]/u, "") : props.label;
  return (
    <View
      testID={props.testID}
      copyText={props.copyText}
      accessibilityLabel={label()}
      accessibilityDescription={props.hint?.detail}
      role={props.onPress ? "link" : undefined}
      onPress={props.onPress}
      tooltip={props.place === "message" && props.hint ? <Tip label={props.hint.label} detail={props.hint.detail} placement="top" /> : undefined}
      class={`h-5 max-w-[204px] flex-row items-center ${tag ? tagLook : `gap-0.5 px-px ${corner.glyph} ${referenceHover}`} ${focusRing}`}
      classList={{ [linkCursor]: props.onPress !== undefined, "h-[18px]": props.size === "small" }}
    >
      {() => props.leading ?? mark(props, tag)}
      <View class="pointer-events-none min-w-0 shrink">
        <Txt
          size={tag || props.size === "small" ? "small" : labelSizes[props.place]}
          tone={tag ? "2" : "reference"} weight={tag ? "normal" : "medium"} lines={1} middle={props.kind === "file"} inFlow
        >
          {label()}
        </Txt>
      </View>
      {props.children}
    </View>
  );
}

import { View, type JSX } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { Glyph, type GlyphKind } from "./Glyph";
import { Icon } from "./Icon";
import type { IconName } from "./icons";
import { IconButton } from "./IconButton";
import { composerOverhang, isNarrow } from "./layout";
import { Presence } from "./motion";
import { corner } from "./control";
import { ControlRow } from "./ControlRow";
import { floating, focusRing, type Tone } from "./styles";
import { Tip } from "./Tip";
import { Txt } from "./Txt";

const noticeFrame = `w-full ${corner.card} ${floating} shadow-sm`;

export type NoticeProps = {
  glyph?: GlyphKind;
  icon?: IconName;
  iconTone?: Tone;
  title: string;
  titleTone?: Tone;
  onTitleClipped?: (clipped: boolean) => void;
  detail?: string;
  tip?: boolean;
  actions?: JSX.Element;
  trailing?: string;
  dismiss?: { label: string; onPress: () => void };
  label?: string;
  testID?: string;
  onPress?: () => void;
};

function Lead(props: Pick<NoticeProps, "glyph" | "icon" | "iconTone">) {
  return (
    <View class="size-4 shrink-0 items-center justify-center">
      <If when={props.glyph}>{(kind) => <Glyph kind={kind()} />}</If>
      <If when={props.glyph ? undefined : props.icon}>{(name) => <Icon name={name()} size={16} tone={props.iconTone ?? "3"} />}</If>
    </View>
  );
}

function Body(props: NoticeProps) {
  const wraps = () => isNarrow();
  return (
    <>
      <Lead glyph={props.glyph} icon={props.icon} iconTone={props.iconTone} />
      <View class="min-w-0 flex-1 gap-0.5 py-1" tooltip={props.tip && !wraps() ? <Tip label={props.title} detail={props.detail} placement="top" /> : undefined}>
        <Txt
          tone={props.titleTone ?? "1"}
          hoverTone={props.onPress ? "1" : undefined}
          lines={wraps() ? undefined : 1}
          shrink
          onTextLayout={props.onTitleClipped ? ({ lines }) => props.onTitleClipped?.(!wraps() && (lines.length > 1 || lines[0]?.text !== props.title)) : undefined}
        >
          {props.title}
        </Txt>
        <If when={props.detail}>{(detail) => <Txt size="small" tone="3" lines={2}>{detail()}</Txt>}</If>
      </View>
      <If when={props.trailing}>{(text) => <Txt size="small" tone="2" hoverTone="1">{text()}</Txt>}</If>
      <If when={props.actions || props.dismiss}>
        <ControlRow height={24}>
          {props.actions}
          <If when={props.dismiss}>
            {(dismiss) => <IconButton icon="close" label={dismiss().label} onPress={dismiss().onPress} />}
          </If>
        </ControlRow>
      </If>
    </>
  );
}

export function Notice(props: NoticeProps) {
  const roomy = () => !props.actions && !props.dismiss;
  const layout = () => `${noticeFrame} min-h-9 flex-row items-center gap-2 py-0.5 pl-3`;
  const spacing = () => ({ "pr-3": roomy(), "pr-[5px]": !roomy(), "flex-wrap": isNarrow() });
  return (
    <If when={props.onPress} else={
      <View testID={props.testID} accessibilityLabel={props.label} class={layout()} classList={spacing()}>
        <Body {...props} />
      </View>
    }>
      {(press) => (
        <BaseButton
          testID={props.testID}
          accessibilityLabel={props.label ?? props.title}
          onPress={press()}
          class={`group hover:bg-surface-2 ${focusRing} ${layout()}`}
          classList={spacing()}
        >
          <Body {...props} />
        </BaseButton>
      )}
    </If>
  );
}

export function NoticeSlot<T>(props: {
  when: T | null | undefined | false | "";
  identity?: unknown;
  swap?: unknown;
  children: (value: () => T) => JSX.Element;
}) {
  return (
    <Presence when={props.when} identity={props.identity} swap={props.swap} class="w-full">
      {(value) => (
        <View class="w-full pb-2" style={{ paddingHorizontal: composerOverhang }}>
          {props.children(value)}
        </View>
      )}
    </Presence>
  );
}

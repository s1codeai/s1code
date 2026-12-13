import { signal, View, type JSX, type ViewRef } from "nsh";
import { Icon } from "../../ui/Icon";
import { Kbd } from "../../ui/Kbd";
import { Pressable } from "../../ui/Pressable";
import { ClipText, Tip, type TipProps } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";

export type RailTileProps = {
  buttonRef?: (button: ViewRef) => void;
  showName?: boolean;
  label: string;
  selected: boolean;
  disabled?: boolean;
  tooltip?: JSX.Element;
  testID?: string;
  children: JSX.Element;
  onPress: () => void;
};

export function RailTile(props: RailTileProps) {
  return (
    <View class="relative w-full items-center">
      <Pressable
        testID={props.testID}
        buttonRef={props.buttonRef}
        label={props.label}
        shape={props.showName ? "option" : "tile"}
        selected={props.selected}
        disabled={props.disabled}
        tooltip={props.tooltip}
        onPress={props.onPress}
      >
        {props.children}
        <If when={props.showName}><Txt size="small" lines={1} grow>{props.label}</Txt></If>
      </Pressable>
    </View>
  );
}

export type PickerRowProps = {
  buttonRef?: (button: ViewRef) => void;
  label: string;
  leading?: JSX.Element;
  note?: string;
  checked: boolean;
  inlineCheck?: boolean;
  disabled?: boolean;
  shortcut?: string;
  shortcutColumn?: boolean;
  accessory?: JSX.Element;
  accessoryShown?: boolean;
  tooltip?: Pick<TipProps, "label" | "detail">;
  testID?: string;
  onPress: () => void;
};

export function PickerRow(props: PickerRowProps) {
  const overAccessory = signal(false);
  const asked = signal(false);
  const labelClipped = signal(false);
  const noteClipped = signal(false);
  const shown = () => [props.label, ...(props.note ? [props.note] : [])];
  const weight = () => props.checked ? "medium" : "normal";
  const ask = (open: boolean) => asked.set(open);
  return (
    <Pressable
      testID={props.testID}
      buttonRef={props.buttonRef}
      label={props.label}
      shape="option"
      selected={props.checked}
      disabled={props.disabled}
      tooltip={props.tooltip
        ? <Tip label={props.tooltip.label} detail={props.tooltip.detail} placement="top" suppressed={overAccessory()} shown={shown()}
          clipped={labelClipped() || (props.note !== undefined && noteClipped())} onOpenChange={ask} />
        : undefined}
      onPress={props.onPress}
    >
      <If when={props.leading}>
        <View class="size-4 shrink-0 items-center justify-center">{props.leading}</View>
      </If>
      <If when={props.inlineCheck} else={
        <ClipText fill text={props.label} probe={asked()} weight={weight()} tone={props.checked ? "1" : "2"} hoverTone="1" onClip={(clipped) => labelClipped.set(clipped)} />
      }>
        <View class="min-w-0 flex-1 flex-row items-center gap-1.5">
          <ClipText text={props.label} probe={asked()} weight={weight()} tone={props.checked ? "1" : "2"} hoverTone="1" onClip={(clipped) => labelClipped.set(clipped)} />
          <If when={props.checked}>
            <Icon name="check" size={12} tone="1" />
          </If>
        </View>
      </If>
      <If when={props.note}>
        {(note) => (
          <View class="max-w-[32%] shrink">
            <ClipText text={note()} probe={asked()} size="small" tone="3" onClip={(clipped) => noteClipped.set(clipped)} />
          </View>
        )}
      </If>
      <If when={!props.inlineCheck}>
        <View class="w-3 shrink-0 items-center">
          <If when={props.checked}>
            <Icon name="check" size={12} tone="1" />
          </If>
        </View>
      </If>
      <If when={props.accessory}>
        <View class="shrink-0" classList={{ "opacity-0 group-hover:opacity-100 group-focus-within:opacity-100": !props.accessoryShown }}
          onMouseEnter={() => overAccessory.set(true)} onMouseLeave={() => overAccessory.set(false)}>
          {props.accessory}
        </View>
      </If>
      <If when={props.shortcutColumn}>
        <View class="w-9 shrink-0 flex-row justify-end">
          <If when={props.shortcut}>{(keys) => <Kbd keys={keys()} />}</If>
        </View>
      </If>
    </Pressable>
  );
}

export function PickerHeader(props: { title: string; detail?: string }) {
  return (
    <View class="h-9 shrink-0 flex-row items-center justify-between gap-2 border-b border-line-1 px-1">
      <Txt tone="2" weight="medium" lines={1}>
        {props.title}
      </Txt>
      <If when={props.detail}>
        {(detail) => (
          <Txt size="small" tone="3" lines={1} shrink>
            {detail()}
          </Txt>
        )}
      </If>
    </View>
  );
}

export function PickerNote(props: { text: string }) {
  return (
    <View class="min-h-8 justify-center px-2.5 py-1.5">
      <Txt size="small" tone="3">
        {props.text}
      </Txt>
    </View>
  );
}

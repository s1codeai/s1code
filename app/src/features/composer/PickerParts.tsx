import { signal, View, type JSX, type ViewRef } from "nsh";
import { Icon } from "../../ui/Icon";
import { Pressable } from "../../ui/Pressable";
import { ClipText, Tip, type TipProps } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";

export type PickerRowProps = {
  buttonRef?: (button: ViewRef) => void;
  label: string;
  leading?: JSX.Element;
  note?: string;
  checked: boolean;
  inlineCheck?: boolean;
  disabled?: boolean;
  trailing?: JSX.Element;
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
      {props.trailing}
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
    </Pressable>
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

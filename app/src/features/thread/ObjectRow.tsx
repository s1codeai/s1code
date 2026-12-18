import { View, type JSX, type PressEvent } from "nsh";
import { Icon } from "../../ui/Icon";
import { isNarrow } from "../../ui/layout";
import { Chevron } from "../../ui/motion";
import { selectionCursor } from "../../ui/selectionCursor";
import { focusRing, rowHover } from "../../ui/styles";
import { Txt } from "../../ui/Txt";

export function ObjectRow(props: {
  testID: string;
  mark: JSX.Element;
  title: string;
  tone: "1" | "2" | "3";
  note?: string;
  noteTestID?: string;
  meta?: JSX.Element;
  label: string;
  description?: string;
  link?: boolean;
  open?: boolean;
  onPress?: (event: PressEvent) => void;
  children?: JSX.Element;
}) {
  const cursor = selectionCursor();
  const interactive = () => !!props.onPress;
  const open = () => props.open === true;
  const role = () => {
    if (props.link) return "link";
    return interactive() ? "button" : undefined;
  };
  const press = (event: PressEvent) => {
    if (props.link) cursor.confirm(event);
    props.onPress?.(event);
  };
  return (
    <View
      testID={props.testID}
      class="-mx-2 rounded-(--radius-row) px-2 py-[3px]"
      classList={{
        [`group ${rowHover} ${focusRing}`]: interactive(),
        "cursor-pointer": interactive() && !cursor.resting(),
        "cursor-default": cursor.resting(),
      }}
      role={role()}
      focusable={interactive()}
      accessibilityLabel={props.label}
      accessibilityDescription={props.description}
      accessibilityState={interactive() && !props.link ? { expanded: open() } : undefined}
      onPress={interactive() ? press : undefined}
      onMouseEnter={cursor.enter}
      onMouseMove={cursor.move()}
      onMouseLeave={cursor.leave}
    >
      <View class="w-full flex-row items-center gap-2">
        {props.mark}
        <Txt size="step" tone={props.tone} lines={1} shrink>{props.title}</Txt>
        <View class="min-w-0 flex-1">
          <If when={isNarrow() || open() ? undefined : props.note}>
            {(note) => <Txt testID={props.noteTestID} size="step" tone="4" lines={1}>{note()}</Txt>}
          </If>
        </View>
        {props.meta}
        <View
          class="w-3.5 shrink-0 items-center justify-center transition-opacity duration-120 ease-out"
          classList={{ "opacity-0 group-hover:opacity-100 group-focus-visible:opacity-100": !open() && !isNarrow() }}
        >
          <If when={interactive()}>
            <If when={props.link} else={<Chevron open={open()} size={14} tone="4" />}>
              <Icon name="chevron-right" size={14} tone="4" />
            </If>
          </If>
        </View>
      </View>
      <If when={open()} else={
        <If when={isNarrow() ? props.note : undefined}>
          {(note) => <Txt testID={props.noteTestID} size="step" tone="4">{note()}</Txt>}
        </If>
      }>
        {props.children}
      </If>
    </View>
  );
}

import { reduceMotion, untracked, View, type JSX, type ViewRef } from "nsh";
import { titleBar } from "nsh/desktop";
import { watch } from "../lib/reactive";
import { InlineInput } from "./InlineInput";
import { isNarrow } from "./layout";
import { Txt } from "./Txt";

const SIDEBAR_GUTTER = 8;
const MAKE_ROOM = { type: "easeOut", duration: 180 } as const;

type TitleBarProps = {
  children?: JSX.Element;
  sidebar?: boolean;
  left: boolean;
  right: boolean;
};

export function TitleBar(props: TitleBarProps) {
  let bar: ViewRef | undefined;
  const gutter = () => (props.sidebar ? SIDEBAR_GUTTER : 0);
  const clearance = (controls: number, meets: boolean) => (meets ? Math.max(controls - gutter(), 0) : 0);
  let shown = untracked(titleBar);
  watch(titleBar, (area) => {
    const before = shown;
    shown = area;
    const moved = area.left !== before.left || area.right !== before.right;
    if (moved && area.height === before.height && !reduceMotion()) bar?.animateLayout(MAKE_ROOM);
  });
  return (
    <View
      ref={(view) => { bar = view; }}
      desktop={{ windowDrag: true }}
      class="shrink-0 flex-row items-center"
      classList={{ "h-10": !isNarrow(), "h-11": isNarrow() }}
      style={{
        minHeight: titleBar().height,
        paddingLeft: clearance(titleBar().left, props.left),
        paddingRight: clearance(titleBar().right, props.right),
      }}
    >
      <View
        class="h-full w-full flex-1 flex-row items-center gap-1"
        classList={{ "px-2": !props.sidebar, "pl-2 pr-0.5": props.sidebar === true }}
      >
        {props.children}
      </View>
    </View>
  );
}

export type TitleLabelProps = {
  text: string;
  editing?: boolean;
  editLabel?: string;
  testID?: string;
  onDoublePress?: () => void;
  onEditDone?: (value: string | null) => void;
};

export function TitleLabel(props: TitleLabelProps) {
  return (
    <View
      testID={props.testID}
      onPress={(event) => {
        if (event.clickCount === 2 && !props.editing) props.onDoublePress?.();
      }}
      class="h-7 min-w-0 shrink flex-row items-center rounded-(--radius-row) px-2 transition-colors duration-100"
      classList={{ "w-[320px] bg-surface-2": props.editing === true, "hover:bg-surface-2": props.onDoublePress !== undefined && !props.editing }}
    >
      <If
        when={props.editing}
        else={
          <Txt weight="medium" lines={1} shrink>
            {props.text}
          </Txt>
        }
      >
        <InlineInput
          testID={props.testID ? `${props.testID}-input` : undefined}
          value={props.text}
          label={props.editLabel ?? props.text}
          onDone={(value) => props.onEditDone?.(value)}
        />
      </If>
    </View>
  );
}

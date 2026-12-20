import { context, View, type JSX } from "nsh";
import { titleBar } from "nsh/desktop";
import { InlineInput } from "./InlineInput";
import { isNarrow } from "./layout";
import { glide } from "./motion";
import { Txt } from "./Txt";

const SIDEBAR_GUTTER = 8;

export const TitleBarClearance = context<{ right: () => number }>({ right: () => 0 });

type TitleBarProps = {
  children?: JSX.Element;
  sidebar?: boolean;
  left: boolean;
  right: boolean;
  height?: number;
};

export function TitleBar(props: TitleBarProps) {
  const gutter = () => (props.sidebar ? SIDEBAR_GUTTER : 0);
  const clearance = (controls: number, meets: boolean) => (meets ? Math.max(controls - gutter(), 0) : 0);
  const right = () => clearance(titleBar().right, props.right);
  const room = glide(() => `${titleBar().left}:${titleBar().right}`, () => titleBar().height, "snap");
  return (
    <View
      ref={room}
      desktop={{ windowDrag: true }}
      class="shrink-0 flex-row items-center"
      classList={{ "h-10": !isNarrow(), "h-11": isNarrow() }}
      style={{
        minHeight: Math.max(titleBar().height, props.height ?? 0),
        paddingLeft: clearance(titleBar().left, props.left),
        paddingRight: right(),
      }}
    >
      <View
        class="h-full w-full flex-1 flex-row items-center gap-1"
        classList={{ "pl-2 pr-3": !props.sidebar, "pl-2 pr-0.5": props.sidebar === true }}
      >
        <TitleBarClearance.Provider value={{ right }}>{props.children}</TitleBarClearance.Provider>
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
      focusable={false}
      onPress={(event) => {
        if (event.clickCount === 2 && !props.editing) props.onDoublePress?.();
      }}
      class="h-7 min-w-0 shrink flex-row items-center rounded-(--radius-row) px-2"
      classList={{ "w-[320px] bg-surface-2": props.editing === true, "cursor-pointer hover:bg-surface-2": props.onDoublePress !== undefined && !props.editing }}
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

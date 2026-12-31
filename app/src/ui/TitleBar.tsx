import { context, View, type JSX } from "nsh";
import { titleBar } from "nsh/desktop";
import { control } from "./control";
import { ControlRow } from "./ControlRow";
import { InlineInput } from "./InlineInput";
import { isNarrow } from "./layout";
import { glide } from "./motion";
import { Txt } from "./Txt";

const SIDEBAR_GUTTER = 8;
const PILL_ROW = 50;

export const titleBarHeight = () => Math.max(isNarrow() ? 44 : 40, titleBar().height);

export const pillBarHeight = () => Math.max(PILL_ROW, titleBarHeight());

export const TitleBarClearance = context<{ right: () => number }>({ right: () => 0 });

type TitleBarProps = {
  children?: JSX.Element;
  sidebar?: boolean;
  pill?: boolean;
  left: boolean;
  right: boolean;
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
      style={{
        height: props.pill ? pillBarHeight() : titleBarHeight(),
        paddingLeft: clearance(titleBar().left, props.left),
        paddingRight: right(),
      }}
    >
      <View class="h-full w-full flex-1 flex-row pl-2" classList={{ "pr-2": !props.sidebar }}>
        <ControlRow height={28} spacing="mixed" fit="grow" class="h-full">
          <TitleBarClearance.Provider value={{ right }}>{props.children}</TitleBarClearance.Provider>
        </ControlRow>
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
      class={`min-w-0 shrink flex-row items-center px-2 ${control[28].height} ${control[28].corner}`}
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

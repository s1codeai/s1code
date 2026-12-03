import { View, type JSX } from "nsh";
import { TitleBar as BaseTitleBar } from "nsh/base";
import { InlineInput } from "./InlineInput";
import { isNarrow } from "./layout";
import { Txt } from "./Txt";

export function TitleBar(props: { children?: JSX.Element; sidebar?: boolean }) {
  return (
    <BaseTitleBar class="shrink-0" classList={{ "h-10": !isNarrow(), "h-11": isNarrow() }}>
      <View
        class="h-full w-full flex-1 flex-row items-center gap-1"
        classList={{ "px-2": !props.sidebar, "pl-2 pr-0.5": props.sidebar === true }}
      >
        {props.children}
      </View>
    </BaseTitleBar>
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
      class="h-[30px] min-w-0 shrink flex-row items-center rounded-lg border border-line-1 bg-surface-2 px-2.5"
      classList={{ "w-[320px]": props.editing === true }}
    >
      <If
        when={props.editing}
        else={
          <Txt lines={1} shrink>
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

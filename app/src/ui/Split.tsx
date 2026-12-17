import { type JSX } from "nsh";
import { ResizablePanel as BasePanel, ResizablePanelGroup as BaseGroup } from "nsh/base";

export type SplitProps = {
  size: number;
  minSize: number;
  maxSize: number;
  label: string;
  first: JSX.Element;
  second: JSX.Element;
  firstVisible?: boolean;
  secondVisible?: boolean;
  maximizeSecond?: boolean;
  onResize: (size: number) => void;
};

export type LeadingSplitProps = {
  size: number;
  minSize: number;
  maxSize: number;
  label: string;
  visible: boolean;
  lead: JSX.Element;
  rest: JSX.Element;
  testID?: string;
  onResize: (size: number) => void;
};

export function LeadingSplit(props: LeadingSplitProps) {
  return (
    <BaseGroup
      testID={props.testID}
      axis="horizontal"
      class="h-full min-w-0 flex-1"
      handleClass="w-px bg-transparent group-hover:bg-line-2 group-active:bg-line-2 group-focus-visible:bg-focus"
      handleAccessibilityLabel={props.label}
      onResize={(event) => {
        if (!props.visible) return;
        const width = event.sizes[0];
        if (width != null) props.onResize(width);
      }}
    >
      <BasePanel size={props.size} minSize={props.minSize} maxSize={props.maxSize} fixed visible={props.visible}>
        {props.lead}
      </BasePanel>
      <BasePanel minSize={360}>{props.rest}</BasePanel>
    </BaseGroup>
  );
}

export function Split(props: SplitProps) {
  const firstVisible = () => props.firstVisible ?? true;
  const secondVisible = () => props.secondVisible ?? true;
  const maximized = () => props.maximizeSecond === true;
  return (
    <BaseGroup
      axis="horizontal"
      class="h-full min-w-0 flex-1"
      handleClass="w-px bg-line-1 group-hover:bg-line-2 group-active:bg-line-2 group-focus-visible:bg-focus"
      handleAccessibilityLabel={props.label}
      onResize={(event) => {
        if (!firstVisible() || !secondVisible() || maximized()) return;
        const width = event.sizes[1];
        if (width != null) props.onResize(width);
      }}
    >
      <BasePanel minSize={360} visible={firstVisible()}>
        {props.first}
      </BasePanel>
      <BasePanel
        size={maximized() ? null : props.size}
        minSize={props.minSize}
        maxSize={maximized() ? null : props.maxSize}
        visible={secondVisible()}
      >
        {props.second}
      </BasePanel>
    </BaseGroup>
  );
}

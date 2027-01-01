import { type JSX } from "nsh";
import { ResizablePanel as BasePanel, ResizablePanelGroup as BaseGroup } from "nsh/base";
import { handleFocus } from "./styles";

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
  overlaySecond?: "full" | "edge";
  sliding?: boolean;
  leavingSecond?: number;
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
      handleClass={`w-px bg-transparent group-hover:bg-line-2 group-active:bg-line-2 ${handleFocus}`}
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
  const leaving = () => props.leavingSecond !== undefined;
  const overlay = () => props.overlaySecond !== undefined || leaving();
  const handle = () => {
    if (overlay()) return "hidden";
    return props.sliding ? "w-px bg-transparent" : `w-px bg-line-1 group-hover:bg-line-2 group-active:bg-line-2 ${handleFocus}`;
  };
  const edge = () => props.overlaySecond === "edge";
  const minSize = () => {
    if (edge()) return 320;
    return overlay() ? 0 : props.minSize;
  };
  const maxSize = () => {
    if (edge()) return 640;
    return overlay() || maximized() ? null : props.maxSize;
  };
  return (
    <BaseGroup
      axis="horizontal"
      class="h-full min-w-0 flex-1"
      disabled={overlay()}
      handleClass={handle()}
      handleAccessibilityLabel={props.label}
      onResize={(event) => {
        if (!firstVisible() || !secondVisible() || maximized() || overlay()) return;
        const width = event.sizes[1];
        if (width != null) props.onResize(width);
      }}
    >
      <BasePanel minSize={overlay() ? 0 : 360} visible={firstVisible()}>
        {props.first}
      </BasePanel>
      <BasePanel
        classList={{
          "absolute inset-y-0 right-0 z-20 w-[36%]": edge(),
          "absolute inset-0 z-20": props.overlaySecond === "full",
          "absolute inset-y-0 z-20": leaving(),
        }}
        style={leaving() ? { width: props.leavingSecond, right: -(props.leavingSecond ?? 0) } : undefined}
        size={maximized() || overlay() ? null : props.size}
        minSize={minSize()}
        maxSize={maxSize()}
        visible={secondVisible()}
      >
        {props.second}
      </BasePanel>
    </BaseGroup>
  );
}

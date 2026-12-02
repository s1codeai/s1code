import { type JSX } from "nsh";
import { ResizablePanel as BasePanel, ResizablePanelGroup as BaseGroup } from "nsh/base";

export type SplitProps = {
  size: number;
  minSize: number;
  maxSize: number;
  label: string;
  first: JSX.Element;
  second: JSX.Element;
  onResize: (size: number) => void;
};

export function Split(props: SplitProps) {
  return (
    <BaseGroup
      axis="horizontal"
      class="h-full min-w-0 flex-1"
      handleClass="w-px bg-line-1 group-hover:bg-line-2 group-active:bg-line-2"
      handleAccessibilityLabel={props.label}
      onResize={(event) => props.onResize(event.sizes[1] ?? props.size)}
    >
      <BasePanel minSize={360}>{props.first}</BasePanel>
      <BasePanel size={props.size} minSize={props.minSize} maxSize={props.maxSize}>
        {props.second}
      </BasePanel>
    </BaseGroup>
  );
}

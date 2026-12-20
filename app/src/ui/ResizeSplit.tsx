import { type JSX } from "nsh";
import { ResizablePanel, ResizablePanelGroup } from "nsh/base";
import { handleFocus } from "./styles";

type Pane = {
  body: () => JSX.Element;
  min: number;
  size?: () => number | undefined;
  visible?: () => boolean;
  onResize?: (size: number) => void;
};

export function ResizeSplit(props: { label: string; first: Pane; second: Pane }) {
  return (
    <ResizablePanelGroup axis="horizontal" class="min-h-0 min-w-0 flex-1"
      handleAccessibilityLabel={props.label}
      handleClass={`w-px bg-line-1 group-hover:w-1 group-hover:bg-line-2 group-active:w-1 group-active:bg-focus ${handleFocus}`}>
      <ResizablePanel minSize={props.first.min} size={props.first.size?.()} visible={props.first.visible?.() ?? true}
        onResize={({ size }) => props.first.onResize?.(size)}>
        {props.first.body()}
      </ResizablePanel>
      <ResizablePanel minSize={props.second.min} size={props.second.size?.()} visible={props.second.visible?.() ?? true}
        onResize={({ size }) => props.second.onResize?.(size)}>
        {props.second.body()}
      </ResizablePanel>
    </ResizablePanelGroup>
  );
}

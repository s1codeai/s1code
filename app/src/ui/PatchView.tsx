import { type JSX } from "nsh";
import { DiffView as BaseDiffView, type DiffFile, type DiffLineRange, type DiffSeparator, type DiffViewRef } from "nsh/base";

export type { DiffFile, DiffLineRange, DiffSeparator, DiffViewRef };

export type PatchViewProps = {
  patch: string;
  layout: "split" | "unified";
  softWrap: boolean;
  testID?: string;
  onSelectionChange?: (range: DiffLineRange | null) => void;
  viewRef?: (ref: DiffViewRef) => void;
  renderFileHeader?: (file: DiffFile) => JSX.Element;
  renderSeparator?: (separator: DiffSeparator) => JSX.Element;
};

export function PatchView(props: PatchViewProps) {
  return (
    <BaseDiffView
      testID={props.testID}
      ref={props.viewRef}
      patch={props.patch}
      onLineSelectionChange={({ range }) => props.onSelectionChange?.(range ?? null)}
      layout={props.layout}
      softWrap={props.softWrap}
      indicators="bars"
      inline="word"
      fontSize={12}
      lineHeight={20}
      renderFileHeader={props.renderFileHeader}
      renderSeparator={props.renderSeparator}
      class="min-h-0 flex-1"
      classes={{
        lineNumber: "text-fg-4",
        lineAdded: "bg-success/10",
        lineDeleted: "bg-destructive/10",
        wordAdded: "bg-success/20",
        wordDeleted: "bg-destructive/20",
        indicatorAdded: "bg-success",
        indicatorDeleted: "bg-destructive",
        filler: "bg-surface-1",
        separator: "bg-surface-1",
        fileHeader: "border-b border-line-1 bg-background",
      }}
    />
  );
}

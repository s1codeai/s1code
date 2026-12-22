import { type JSX } from "nsh";
import { DiffView as BaseDiffView, type DiffAnnotation, type DiffFile, type DiffLineRange, type DiffSeparator, type DiffViewRef } from "nsh/base";
import type { DiffColorScheme } from "../store/types";
import { codeMetrics } from "./appearance";
import { textTone, type Tone } from "./styles";

export type { DiffAnnotation, DiffFile, DiffLineRange, DiffSeparator, DiffViewRef };

type DiffColor = { tone: Tone; indicator: string; line: string; word: string };

export const diffColors: Record<DiffColorScheme, { added: DiffColor; removed: DiffColor }> = {
  redGreen: {
    added: { tone: "success", indicator: "bg-success", line: "bg-success/10", word: "bg-success/20" },
    removed: { tone: "destructive", indicator: "bg-destructive", line: "bg-destructive/10", word: "bg-destructive/20" },
  },
  blueOrange: {
    added: { tone: "diff-blue", indicator: "bg-diff-blue", line: "bg-diff-blue/10", word: "bg-diff-blue/20" },
    removed: { tone: "diff-orange", indicator: "bg-diff-orange", line: "bg-diff-orange/10", word: "bg-diff-orange/20" },
  },
};

export type PatchViewProps = {
  patch: string;
  layout: "split" | "unified";
  colorScheme: DiffColorScheme;
  softWrap: boolean;
  ignoreWhitespace?: boolean;
  testID?: string;
  onSelectionChange?: (range: DiffLineRange | null) => void;
  viewRef?: (ref: DiffViewRef) => void;
  renderFileHeader?: (file: DiffFile) => JSX.Element;
  annotations?: DiffAnnotation[];
  renderAnnotation?: (annotation: DiffAnnotation) => JSX.Element;
  renderAddAnnotation?: (range: DiffLineRange) => JSX.Element;
  renderSeparator?: (separator: DiffSeparator) => JSX.Element;
  workbench?: boolean;
  onContentHeight?: (height: number) => void;
};

export function PatchView(props: PatchViewProps) {
  const colors = () => diffColors[props.colorScheme];
  return (
    <BaseDiffView
      testID={props.testID}
      ref={props.viewRef}
      patch={props.patch}
      onLineSelectionChange={({ range }) => props.onSelectionChange?.(range ?? null)}
      layout={props.layout}
      softWrap={props.softWrap}
      ignoreWhitespace={props.ignoreWhitespace}
      indicators={props.workbench ? "classic" : "bars"}
      onScroll={props.onContentHeight ? ({ contentSize }) => props.onContentHeight?.(contentSize.height) : undefined}
      inline="word"
      fontSize={codeMetrics(12, 20).fontSize}
      lineHeight={codeMetrics(12, 20).lineHeight}
      renderFileHeader={props.renderFileHeader}
      annotations={props.annotations}
      renderAnnotation={props.renderAnnotation}
      renderAddAnnotation={props.renderAddAnnotation}
      renderSeparator={props.renderSeparator}
      class="min-h-0 flex-1"
      classes={{
        lineNumber: "text-fg-4",
        lineNumberAdded: `${textTone[colors().added.tone]} ${props.workbench ? "" : colors().added.word}`,
        lineNumberDeleted: `${textTone[colors().removed.tone]} ${props.workbench ? "" : colors().removed.word}`,
        lineAdded: colors().added.line,
        lineDeleted: colors().removed.line,
        wordAdded: colors().added.word,
        wordDeleted: colors().removed.word,
        indicatorAdded: props.workbench ? textTone[colors().added.tone] : colors().added.indicator,
        indicatorDeleted: props.workbench ? textTone[colors().removed.tone] : colors().removed.indicator,
        filler: "bg-surface-1",
        separator: props.workbench ? "bg-background" : "bg-surface-1",
        fileHeader: "border-b border-line-1 bg-background",
      }}
    />
  );
}

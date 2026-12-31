import { signal, View } from "nsh";
import { DiffView as BaseDiffView, type DiffViewProps } from "nsh/base";
import type { DiffColorScheme } from "../store/types";
import { codeMetrics, codeSizes } from "./appearance";
import { textTone, type Tone } from "./styles";
import { Txt } from "./Txt";

export type { DiffAnnotation, DiffFile, DiffLineRange, DiffViewRef } from "nsh/base";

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

type PatchViewProps = Pick<DiffViewProps,
  "ignoreWhitespace" | "onLineSelectionChange" | "renderFileHeader" | "annotations" | "renderAnnotation" | "renderAddAnnotation" | "renderSeparator" | "onScroll"
> & {
  patch: string;
  layout: "split" | "unified";
  colorScheme: DiffColorScheme;
  softWrap: boolean;
  viewRef?: DiffViewProps["ref"];
};

const metrics = () => codeMetrics(12, 20);
export const patchLine = () => metrics().lineHeight;
const inset = 8;
const barWidth = 3;
const rulerDigits = 40;
const digitWidth = signal(0);
const characterWidth = () => digitWidth() ? digitWidth() * metrics().fontSize / codeSizes.normal : metrics().fontSize * 0.6;

export const numberColumn = (last: number) => Math.ceil(characterWidth() * Math.max(2, String(last).length) + 0.5) + inset;

export function wrapColumns(width: number, lastLine: number, side: "both" | "split"): number {
  const numbers = numberColumn(lastLine) * (side === "both" ? 2 : 1) + inset;
  const text = (side === "both" ? width : width / 2) - numbers - characterWidth() * 2 - barWidth - 2 * inset;
  return Math.max(1, Math.floor(text / characterWidth()));
}

export function PatchRuler() {
  return (
    <View class="pointer-events-none absolute left-0 top-0 opacity-0" accessibilityElementsHidden
      onLayout={({ bounds }) => digitWidth.set(bounds.size.width / rulerDigits)}>
      <Txt size="code" inFlow>{"0".repeat(rulerDigits)}</Txt>
    </View>
  );
}

export function PatchView(props: PatchViewProps) {
  const colors = () => diffColors[props.colorScheme];
  return (
    <BaseDiffView
      ref={props.viewRef}
      patch={props.patch}
      onLineSelectionChange={props.onLineSelectionChange}
      layout={props.layout}
      softWrap={props.softWrap}
      ignoreWhitespace={props.ignoreWhitespace}
      indicators="classic"
      onScroll={props.onScroll}
      inline="word"
      fontSize={metrics().fontSize}
      lineHeight={metrics().lineHeight}
      renderFileHeader={props.renderFileHeader}
      annotations={props.annotations}
      renderAnnotation={props.renderAnnotation}
      renderAddAnnotation={props.renderAddAnnotation}
      renderSeparator={props.renderSeparator}
      class="min-h-0 flex-1"
      classes={{
        lineNumber: "text-fg-4",
        lineNumberAdded: textTone[colors().added.tone],
        lineNumberDeleted: textTone[colors().removed.tone],
        lineAdded: colors().added.line,
        lineDeleted: colors().removed.line,
        wordAdded: colors().added.word,
        wordDeleted: colors().removed.word,
        indicatorAdded: textTone[colors().added.tone],
        indicatorDeleted: textTone[colors().removed.tone],
        filler: "bg-surface-1",
        separator: "bg-background",
        fileHeader: "border-b border-line-1 bg-background",
      }}
    />
  );
}

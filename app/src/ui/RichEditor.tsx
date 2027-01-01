import { command, defineExtension, RichEditor as BaseRichEditor, type RichEditorPastedFiles, type RichEditorSession } from "nsh/base";
import { composerLineHeight, composerTextMaxHeight } from "./layout";

export {
  type RichNodeJSON,
  command,
  createRichEditor,
  defineExtension,
  Document,
  focus,
  HardBreak,
  History,
  insertContent,
  insertContentAt,
  insertText,
  deleteRange,
  insertMention,
  Paragraph,
  RichEditorPlugin,
  richExtension,
  replaceSuggestion,
  scrollIntoView,
  setSuggestionOpen,
  suggestion,
  type RichDecoration,
  type RichEditorSession,
  type RichNodeViewProps,
  type RichRange,
  type RichStepJSON,
} from "nsh/base";

export const LineBreak = defineExtension({
  name: "lineBreak",
  priority: 900,
  addKeyboardShortcuts: () => ({ "Shift-Enter": command("splitBlock") }),
});

export type MarkdownStyle = "syntax" | "concealed" | "strong" | "emphasis" | "strike" | "code" | "heading1" | "heading2" | "heading3" | "quote" | "marker" | "listIndent" | "markerGap" | "link" | "fence" | "cjkPunctuation";

export const markdownWidgets = {
  bullet: "mx-1 size-1.5 align-middle rounded-full bg-fg-2",
  box: "mr-1.5 size-3.5 align-middle rounded-(--radius-glyph) border border-fg-4",
  boxDone: "mr-1.5 size-3.5 align-middle rounded-(--radius-glyph) bg-fg-3",
};

export type MarkdownBlock = "quote" | "fence" | "fenceTop" | "fenceBottom" | "fenceOnly";

const fenceBlock = "-mx-1.5 bg-surface-2 px-1.5";

export const markdownBlocks: Record<MarkdownBlock, string> = {
  quote: "border-l-2 border-line-2 pl-2.5",
  fence: fenceBlock,
  fenceTop: `${fenceBlock} rounded-t-(--radius-compact)`,
  fenceBottom: `${fenceBlock} rounded-b-(--radius-compact)`,
  fenceOnly: `${fenceBlock} rounded-(--radius-compact)`,
};

const listSpace = "font-mono leading-5 tracking-[-3px]";

export const markdownClasses: Record<MarkdownStyle, string> = {
  syntax: "text-fg-4",
  concealed: "text-[0.01px] leading-[0px] text-transparent",
  strong: "font-semibold",
  emphasis: "italic",
  strike: "line-through",
  code: "rounded-(--radius-glyph) bg-surface-2 font-mono text-[14px] leading-5",
  heading1: "text-[20px] leading-6 font-semibold tracking-tight",
  heading2: "text-[18px] leading-6 font-semibold tracking-tight",
  heading3: "text-[16px] leading-6 font-semibold",
  quote: "text-fg-3",
  marker: "font-mono leading-5 text-fg-2",
  listIndent: listSpace,
  markerGap: listSpace,
  link: "rounded-(--radius-glyph) text-reference hover:bg-reference-hover",
  fence: "font-mono text-[14px] leading-5 text-fg-2",
  cjkPunctuation: "font-[family-name:PingFang_SC,Hiragino_Sans_GB,Microsoft_YaHei,Noto_Sans_CJK_SC,sans-serif]",
};

export type RichEditorProps = {
  editor: RichEditorSession;
  placeholder: string;
  hasAttachmentButton?: boolean;
  annotation?: boolean;
  page?: boolean;
  stacked?: boolean;
  roomy?: boolean;
  autoFocus?: boolean;
  testID?: string;
  pasteMaxSize?: number;
  onContentSizeChange?: (event: { contentSize: { width: number; height: number } }) => void;
  onPasteFiles?: (event: PastedFiles) => void;
};

export type PastedFiles = RichEditorPastedFiles;

function roomFor(props: RichEditorProps) {
  if (props.page) return undefined;
  if (props.annotation) return 110;
  return props.stacked ? composerTextMaxHeight() : composerLineHeight;
}

export function RichEditor(props: RichEditorProps) {
  return (
    <BaseRichEditor
      autoFocus={props.autoFocus}
      showOnlyWhenEditable={false}
      editor={props.editor}
      testID={props.testID}
      placeholder={props.placeholder}
      accessibilityLabel={props.placeholder}
      onContentSizeChange={props.onContentSizeChange}
      pasteMaxSize={props.pasteMaxSize}
      onPasteFiles={({ paste }) => props.onPasteFiles?.(paste)}
      class={props.annotation ? "min-w-0 text-[14px] leading-[22px] text-fg-1" : "min-w-0 text-[15px] leading-6 text-fg-1"}
      classList={{
        "min-h-[22px] flex-1": props.annotation === true,
        "min-h-6": !props.annotation && !props.page && props.roomy !== true,
        "min-h-12": props.roomy === true,
        "min-h-40 w-full": props.page === true,
        "flex-1 pr-2": !props.annotation && !props.page && !props.stacked,
        "pl-2": !props.stacked && props.hasAttachmentButton,
        "pl-[5px]": !props.annotation && !props.page && !props.stacked && !props.hasAttachmentButton,
        "w-full": props.stacked === true,
      }}
      style={{ maxHeight: roomFor(props) }}
      classes={{
        nodes: { mention: "align-baseline", attachment: props.annotation ? "align-middle" : "align-baseline" },
        content: props.stacked ? "overflow-hidden pl-3 pr-3" : "overflow-hidden",
        placeholder: "text-fg-4",
        caret: "bg-fg-1",
        selection: "bg-focus/25",
      }}
    />
  );
}

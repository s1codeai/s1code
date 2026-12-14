import { RichEditor as BaseRichEditor, type RichEditorPastedFiles, type RichEditorSession } from "nsh/base";
import { composerTextMaxHeight } from "./layout";

export {
  type RichNodeJSON,
  createRichEditor,
  defineExtension,
  Document,
  focus,
  HardBreak,
  History,
  insertContent,
  insertMention,
  Paragraph,
  RichEditorPlugin,
  richExtension,
  replaceSuggestion,
  setSuggestionOpen,
  suggestion,
  type RichDecoration,
  type RichEditorSession,
  type RichNodeViewProps,
  type RichRange,
} from "nsh/base";

export type MarkdownStyle = "syntax" | "strong" | "emphasis" | "strike" | "code" | "heading" | "quote" | "marker" | "link" | "fence" | "cjkPunctuation";

export const markdownClasses: Record<MarkdownStyle, string> = {
  syntax: "text-fg-4",
  strong: "font-semibold",
  emphasis: "italic",
  strike: "line-through",
  code: "rounded-(--radius-glyph) bg-surface-2 font-mono text-[13.5px]",
  heading: "font-semibold",
  quote: "text-fg-3",
  marker: "text-fg-3",
  link: "text-focus",
  fence: "font-mono text-[13.5px] text-fg-2",
  cjkPunctuation: "font-[family-name:PingFang_SC,Hiragino_Sans_GB,Microsoft_YaHei,Noto_Sans_CJK_SC,sans-serif]",
};

export type RichEditorProps = {
  editor: RichEditorSession;
  placeholder: string;
  hasAttachmentButton: boolean;
  stacked?: boolean;
  roomy?: boolean;
  autoFocus?: boolean;
  testID?: string;
  pasteMaxSize?: number;
  onContentSizeChange?: (event: { contentSize: { width: number; height: number } }) => void;
  onPasteFiles?: (event: PastedFiles) => void;
};

export type PastedFiles = RichEditorPastedFiles;

export function RichEditor(props: RichEditorProps) {
  return (
    <BaseRichEditor
      autoFocus={props.autoFocus}
      editor={props.editor}
      testID={props.testID}
      placeholder={props.placeholder}
      accessibilityLabel={props.placeholder}
      onContentSizeChange={props.onContentSizeChange}
      pasteMaxSize={props.pasteMaxSize}
      onPasteFiles={({ paste }) => props.onPasteFiles?.(paste)}
      class="min-w-0 text-[15px] leading-6 text-fg-1"
      classList={{
        "min-h-6": props.roomy !== true,
        "min-h-12": props.roomy === true,
        "flex-1 pr-2": !props.stacked,
        "pl-2": !props.stacked && props.hasAttachmentButton,
        "pl-3": !props.stacked && !props.hasAttachmentButton,
        "w-full": props.stacked === true,
      }}
      style={{ maxHeight: composerTextMaxHeight() }}
      classes={{
        content: props.stacked ? "pl-3.5 pr-3" : undefined,
        placeholder: "text-fg-4",
        caret: "bg-fg-1",
        selection: "bg-focus/25",
      }}
    />
  );
}

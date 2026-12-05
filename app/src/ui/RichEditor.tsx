import { RichEditor as BaseRichEditor, type RichEditorSession } from "nsh/base";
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
  type RichEditorSession,
  type RichNodeViewProps,
  type RichRange,
} from "nsh/base";

export type RichEditorProps = {
  editor: RichEditorSession;
  placeholder: string;
  hasAttachmentButton: boolean;
  stacked?: boolean;
  roomy?: boolean;
  autoFocus?: boolean;
  testID?: string;
  onContentSizeChange?: (event: { contentSize: { width: number; height: number } }) => void;
};

export function RichEditor(props: RichEditorProps) {
  return (
    <BaseRichEditor
      autoFocus={props.autoFocus}
      editor={props.editor}
      testID={props.testID}
      placeholder={props.placeholder}
      accessibilityLabel={props.placeholder}
      onContentSizeChange={props.onContentSizeChange}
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

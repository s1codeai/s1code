import { RichEditor as BaseRichEditor, type RichEditorSession } from "nsh/base";
import { composerTextMaxHeight } from "./layout";

export {
  type RichNodeJSON,
  createRichEditor,
  defineExtension,
  Document,
  HardBreak,
  History,
  insertMention,
  Paragraph,
  RichEditorPlugin,
  richExtension,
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
  testID?: string;
};

export function RichEditor(props: RichEditorProps) {
  return (
    <BaseRichEditor
      editor={props.editor}
      testID={props.testID}
      placeholder={props.placeholder}
      accessibilityLabel={props.placeholder}
      class="min-w-0 flex-1 min-h-6 pr-2 text-[15px] leading-6 text-fg-1"
      classList={{ "pl-2": props.hasAttachmentButton, "pl-3": !props.hasAttachmentButton }}
      style={{ maxHeight: composerTextMaxHeight() }}
      classes={{ placeholder: "text-fg-4", caret: "bg-fg-1", selection: "bg-focus/25" }}
    />
  );
}

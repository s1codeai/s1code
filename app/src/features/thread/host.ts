import { context, type JSX } from "nsh";
import { t } from "nsh/i18n";
import type { SelectionContextView, ThreadRef, ThreadView } from "../../store/types";

export type ChatHost = {
  briefedBy(thread: ThreadView | undefined): string | undefined;
  waitsFor(thread: ThreadView): string;
  openItem(thread: ThreadRef, record: SelectionContextView): void;
  ownsFiles(thread: ThreadView | undefined): boolean;
  files(itemIds: string[]): JSX.Element;
};

export const ChatHostContext = context<ChatHost>({
  briefedBy: () => undefined,
  waitsFor: () => t("queue.pending"),
  openItem: () => {},
  ownsFiles: () => false,
  files: () => null,
});

import { context } from "nsh";
import { t } from "nsh/i18n";
import type { SelectionContextView, ThreadRef, ThreadView } from "../../store/types";

export type ChatHost = {
  briefedBy(thread: ThreadView | undefined): string | undefined;
  waitsFor(thread: ThreadView): string;
  openChat(from: ThreadView | undefined, chat: ThreadRef): boolean;
  openItem(thread: ThreadRef, record: SelectionContextView): void;
};

export const ChatHostContext = context<ChatHost>({
  briefedBy: () => undefined,
  waitsFor: () => t("queue.pending"),
  openChat: () => false,
  openItem: () => {},
});

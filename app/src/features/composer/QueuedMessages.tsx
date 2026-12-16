import { Scroll, View } from "nsh";
import { t } from "nsh/i18n";
import { plainContextText } from "../../store/threads";
import type { ItemView } from "../../store/types";
import { Icon } from "../../ui/Icon";
import { NoticeSlot } from "../../ui/Notice";
import { Txt } from "../../ui/Txt";
import { scopedTestId, ThreadScopeContext } from "../thread/scope";
import { Frame } from "./Frame";

function preview(item: ItemView): string {
  const text = plainContextText(item.text).replace(/\s+/g, " ").trim();
  return [text, ...item.attachments.map((file) => file.name)].filter(Boolean).join(" · ");
}

export function QueuedMessages() {
  const scope = ThreadScopeContext();
  return (
    <NoticeSlot when={scope.queued().length ? scope.queued() : undefined} identity={scope.threadId()}>
      {(messages) => (
        <Frame kind="dock-flush" testID={scopedTestId(scope, "queued-messages")}>
          <View class="min-h-9 flex-row items-start gap-2 px-3 py-2">
            <View class="h-[18px] shrink-0 flex-row items-center gap-1.5">
              <Icon name="queue" size={14} tone="3" />
              <Txt size="small" tone="2" weight="medium" tabular>{t("composer.queued", { count: messages().length })}</Txt>
            </View>
            <Scroll smoothWheel class="max-h-[84px] min-w-0 flex-1" contentClass="gap-1">
              <Each of={messages()} key={(item) => item.itemId}>
                {(item) => <Txt lines={1}>{preview(item())}</Txt>}
              </Each>
            </Scroll>
          </View>
        </Frame>
      )}
    </NoticeSlot>
  );
}

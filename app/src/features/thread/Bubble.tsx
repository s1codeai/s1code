import { View } from "nsh";
import { t } from "nsh/i18n";
import { item } from "../../store/client";
import { Txt } from "../../ui/Txt";

export function Bubble(props: { itemId: string }) {
  const value = () => item(props.itemId);
  return (
    <View class="w-full items-end gap-1">
      <If when={value()?.delegatedBy}>
        {(agent) => (
          <Txt size="small" tone="4">
            {t("thread.delegatedBy", { agent: agent() })}
          </Txt>
        )}
      </If>
      <If when={(value()?.text ?? "").length > 0}>
        <View testID={`bubble-${props.itemId}`} class="max-w-[86%] rounded-(--radius-input) bg-surface-2 px-[13px] py-2">
          <Txt size="body">{value()?.text ?? ""}</Txt>
        </View>
      </If>
      <If when={(value()?.attachments.length ?? 0) > 0}>
        <View class="max-w-[86%] flex-row flex-wrap justify-end gap-1.5" testID={`attachments-${props.itemId}`}>
          <Each of={value()?.attachments ?? []} key="index">
            {(attachment) => (
              <View class="h-7 flex-row items-center gap-1.5 rounded-full border border-line-2 bg-raised px-3">
                <Txt size="small" tone="4">
                  {attachment().kind === "image" ? t("attachment.image") : t("attachment.file")}
                </Txt>
                <Txt size="small" lines={1} shrink>
                  {attachment().name}
                </Txt>
              </View>
            )}
          </Each>
        </View>
      </If>
    </View>
  );
}

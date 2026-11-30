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
      <View testID={`bubble-${props.itemId}`} class="max-w-[86%] rounded-(--radius-input) bg-surface-2 px-[13px] py-2">
        <Txt size="body">{value()?.text ?? ""}</Txt>
      </View>
    </View>
  );
}

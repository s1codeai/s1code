import { View } from "nsh";
import { t } from "nsh/i18n";
import { item } from "../../store/client";
import { Markdown } from "../../ui/Markdown";
import { Txt } from "../../ui/Txt";
import { openLink } from "./open";

export function PlanCard(props: { itemId: string }) {
  const value = () => item(props.itemId);
  return (
    <View testID={`plan-${props.itemId}`} class="w-full gap-1.5 rounded-(--radius-panel) border border-line-2 px-3 py-2.5">
      <Txt size="small" tone="3" weight="medium">
        {t("plan.proposed")}
      </Txt>
      <Markdown text={value()?.text ?? ""} streaming={value()?.status === "running"} onLinkPress={openLink} />
    </View>
  );
}

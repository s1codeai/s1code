import { View } from "nsh";
import { t } from "nsh/i18n";
import { formatStamp } from "../../i18n/format";
import { IconButton } from "../../ui/IconButton";
import { isNarrow } from "../../ui/layout";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { prefs } from "../settings/prefs";
import { copyText } from "../../shared/feedback";
import { scopedTestId, ThreadScopeContext } from "./scope";

export function Footer(props: { itemId: string; endedAt: number }) {
  const scope = ThreadScopeContext();
  const copy = () => copyText(scope.item(props.itemId)?.text ?? "");
  return (
    <View
      class="-ml-[5px] flex-row items-center gap-1"
      classList={{ "opacity-0 transition-opacity duration-150 group-hover:opacity-100 group-focus-within:opacity-100": !isNarrow() }}
    >
      <IconButton
        icon="copy"
        iconSize={14}
        size={24}
        label={t("thread.copy")}
        tooltip={<Tip label={t("thread.copy")} placement="bottom" />}
        onPress={copy}
        testID={scopedTestId(scope, "copy-answer")}
      />
      <View class="pl-1">
        <Txt tone="4" tabular>
          {formatStamp(props.endedAt, prefs().timeFormat)}
        </Txt>
      </View>
    </View>
  );
}

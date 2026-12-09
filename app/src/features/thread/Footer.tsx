import { View } from "nsh";
import { t } from "nsh/i18n";
import { formatStamp } from "../../i18n/format";
import { isNarrow } from "../../ui/layout";
import { Txt } from "../../ui/Txt";
import { prefs } from "../settings/prefs";
import { CopyIconButton } from "../../shared/CopyButton";
import { scopedTestId, ThreadScopeContext } from "./scope";

export function Footer(props: { itemId: string; endedAt: number }) {
  const scope = ThreadScopeContext();
  return (
    <View
      class="-ml-[5px] flex-row items-center gap-1"
      classList={{ "opacity-0 transition-opacity duration-150 group-hover:opacity-100 group-focus-within:opacity-100": !isNarrow() }}
    >
      <CopyIconButton
        iconSize={14}
        size={24}
        label={t("thread.copy")}
        tip={{ placement: "bottom" }}
        text={() => scope.item(props.itemId)?.text ?? ""}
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

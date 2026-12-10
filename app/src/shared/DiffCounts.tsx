import { View } from "nsh";
import { t } from "nsh/i18n";
import { currentEnvId } from "../store/selection";
import { LOCAL, settingsIn } from "../store/session";
import { diffColors } from "../ui/PatchView";
import { Txt } from "../ui/Txt";

export function DiffCounts(props: { added: number; removed: number; showZero?: boolean }) {
  const colors = () => diffColors[settingsIn(currentEnvId() ?? LOCAL).diff.colorScheme];
  return (
    <View class="shrink-0 flex-row gap-[5px]">
      <If when={props.showZero || props.added > 0 || props.removed === 0}>
        <Txt tone={props.added === 0 ? "4" : colors().added.tone} tabular>
          {t("diff.added", { count: props.added })}
        </Txt>
      </If>
      <If when={props.showZero || props.removed > 0}>
        <Txt tone={props.removed === 0 ? "4" : colors().removed.tone} tabular>
          {t("diff.removed", { count: props.removed })}
        </Txt>
      </If>
    </View>
  );
}

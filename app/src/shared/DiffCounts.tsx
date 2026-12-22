import { View } from "nsh";
import { t } from "nsh/i18n";
import { currentEnvId } from "../store/selection";
import { LOCAL, settingsIn } from "../store/session";
import { clamp } from "../lib/collections";
import { diffColors } from "../ui/PatchView";
import { Txt } from "../ui/Txt";

export function DiffCounts(props: { added: number; removed: number; showZero?: boolean; compact?: boolean; small?: boolean; columnWidth?: number; envId?: string }) {
  const colors = () => diffColors[settingsIn(props.envId ?? currentEnvId() ?? LOCAL).diff.colorScheme];
  const width = () => clamp(Math.round(20 * props.added / (props.added + props.removed)), 2, 18);
  const aligned = () => props.columnWidth !== undefined;
  const font = () => props.compact || props.small || aligned() ? "small" : "ui";
  return (
    <View class="shrink-0 flex-row items-center gap-[5px]">
      <If when={aligned() || props.showZero || props.added > 0 || props.removed === 0}>
        <View class="shrink-0 items-end" style={{ width: props.columnWidth }}>
          <If when={!aligned() || props.showZero || props.added > 0}>
            <Txt size={font()} tone={props.added === 0 ? "4" : colors().added.tone} tabular>
              {t("diff.added", { count: props.added })}
            </Txt>
          </If>
        </View>
      </If>
      <If when={aligned() || props.showZero || props.removed > 0}>
        <View class="shrink-0 items-end" style={{ width: props.columnWidth }}>
          <If when={!aligned() || props.showZero || props.removed > 0}>
            <Txt size={font()} tone={props.removed === 0 ? "4" : colors().removed.tone} tabular>
              {t("diff.removed", { count: props.removed })}
            </Txt>
          </If>
        </View>
      </If>
      <If when={props.compact && props.added > 0 && props.removed > 0}>
        <View class="h-1 w-[22px] flex-row gap-0.5 opacity-80" testID="diff-bar" accessibilityElementsHidden>
          <View class={`rounded-(--radius-cell) ${colors().added.indicator}`} style={{ width: width() }} />
          <View class={`flex-1 rounded-(--radius-cell) ${colors().removed.indicator}`} />
        </View>
      </If>
    </View>
  );
}

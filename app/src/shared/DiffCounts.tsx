import { View } from "nsh";
import { t } from "nsh/i18n";
import { clamp } from "../lib/collections";
import { corner } from "../ui/control";
import { diffTones } from "./diffPrefs";
import { Txt } from "../ui/Txt";

export function DiffCounts(props: { added: number; removed: number; showZero?: boolean; compact?: boolean; small?: boolean; columnWidth?: number }) {
  const colors = diffTones;
  const width = () => clamp(Math.round(20 * props.added / (props.added + props.removed)), 2, 18);
  const aligned = () => props.columnWidth !== undefined;
  const font = () => props.compact || props.small || aligned() ? "small" : "ui";
  return (
    <View class="shrink-0 flex-row items-center gap-1.5">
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
        <View class="h-1 w-5.5 flex-row gap-0.5 opacity-80" testID="diff-bar" accessibilityElementsHidden>
          <View class={`${corner.cell} ${colors().added.indicator}`} style={{ width: width() }} />
          <View class={`flex-1 ${corner.cell} ${colors().removed.indicator}`} />
        </View>
      </If>
    </View>
  );
}

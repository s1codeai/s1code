import { computed, locale, Scroll, signal, View } from "nsh";
import { t } from "nsh/i18n";
import type { WorkstreamColor, WorkstreamLookView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { MicroButton } from "../../ui/IconButton";
import { Input } from "../../ui/Input";
import { ColorCell, lookColumns, lookPanel, lookScroll, LookTrigger, paintLook, PickCell, pickOf, plainLook } from "../../ui/PickIcon";
import { pickIcons, type PickIconName } from "../../ui/pickIcons";
import { Popover, popoverMargin } from "../../ui/Popover";
import { scrollbarTheme } from "../../ui/scrollbar";
import { fieldFocus, searchFrame } from "../../ui/styles";
import { Txt } from "../../ui/Txt";
import { colors, searchPicks } from "./look";

const colorNames: Record<WorkstreamColor, () => string> = {
  red: () => t("workstream.color.red"),
  orange: () => t("workstream.color.orange"),
  yellow: () => t("workstream.color.yellow"),
  green: () => t("workstream.color.green"),
  cyan: () => t("workstream.color.cyan"),
  blue: () => t("workstream.color.blue"),
  purple: () => t("workstream.color.purple"),
  pink: () => t("workstream.color.pink"),
};

const pickLabel = (name: PickIconName) => locale().startsWith("zh") ? pickIcons[name].zh : pickIcons[name].en;

export function LookPicker(props: { look: WorkstreamLookView; onChange: (look: WorkstreamLookView) => void }) {
  const query = signal("");
  const found = computed(() => searchPicks(query()));
  const lines = computed(() => {
    const names = found();
    return Array.from({ length: Math.ceil(names.length / lookColumns) }, (_, line) => names.slice(line * lookColumns, (line + 1) * lookColumns));
  });
  const paint = (color: WorkstreamColor | null) => props.onChange(paintLook(props.look, color));
  return (
    <View testID="look-picker" class={lookPanel}>
      <View class={`flex-row items-center ${searchFrame} ${fieldFocus}`}>
        <Icon name="search" tone="3" />
        <Input value={query()} onChange={(value) => query.set(value)} placeholder={t("workstream.searchIcons")} variant="line" small autoFocus testID="look-search"
          onSubmit={() => {
            const [first] = found();
            if (query().trim() && first) props.onChange({ ...props.look, icon: first });
          }} />
        <If when={query()}><MicroButton icon="close" label={t("forge.clearSearch")} onPress={() => query.set("")} /></If>
      </View>
      <Scroll scrollbar={scrollbarTheme} smoothWheel class={lookScroll} testID="look-icons">
        <If when={lines().length > 0} else={<View class="h-20 items-center justify-center"><Txt size="small" tone="3">{t("workstream.noIcons")}</Txt></View>}>
          <Each of={lines()}>
            {(line) => (
              <View class="flex-row">
                <Each of={line()} key={(name) => name}>
                  {(name) => <PickCell look={{ ...props.look, icon: name() }} selected={pickOf(props.look.icon) === name()} label={pickLabel(name())} testID={`look-icon-${name()}`}
                    onPress={() => props.onChange({ ...props.look, icon: name() })} />}
                </Each>
              </View>
            )}
          </Each>
        </If>
      </Scroll>
      <View class="flex-row border-t border-line-1 pt-1.5" role="radiogroup" accessibilityLabel={t("workstream.color")}>
        <ColorCell color={null} selected={!props.look.color} label={t("workstream.color.none")} testID="look-color-none" onPress={() => paint(null)} />
        <Each of={colors}>
          {(color) => <ColorCell color={color()} selected={props.look.color === color()} label={colorNames[color()]()} testID={`look-color-${color()}`} onPress={() => paint(color())} />}
        </Each>
      </View>
      <If when={!!props.look.icon || !!props.look.color}>
        <Button variant="ghost" size="small" label={t("workstream.resetLook")} testID="look-reset" onPress={() => props.onChange(plainLook)} />
      </If>
    </View>
  );
}

export function LookButton(props: { look: WorkstreamLookView; onChange: (look: WorkstreamLookView) => void; framed?: boolean; testID: string }) {
  const open = signal(false);
  return (
    <Popover open={open()} size="medium" picker margin={popoverMargin()} onOpenChange={(next) => open.set(next)}
      trigger={<LookTrigger look={props.look} label={t("workstream.changeIcon")} open={open()} framed={props.framed} testID={props.testID} />}>
      <If when={open()}><LookPicker look={props.look} onChange={props.onChange} /></If>
    </Popover>
  );
}

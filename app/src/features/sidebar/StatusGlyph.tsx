import { View } from "nsh";
import { t } from "nsh/i18n";
import { Glyph, type GlyphKind } from "../../ui/Glyph";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { Swap, type SwapKind } from "../../ui/motion";
import type { Tone } from "../../ui/styles";
import type { RowState } from "./view";

type Mark = { glyph: GlyphKind } | { icon: IconName; tone: Tone } | null;

const states: Record<RowState, { mark: Mark; label: () => string }> = {
  attention: { mark: { glyph: "warning" }, label: () => t("state.attention") },
  error: { mark: { glyph: "destructive" }, label: () => t("state.error") },
  unread: { mark: { glyph: "focus" }, label: () => t("state.unread") },
  working: { mark: null, label: () => t("state.working") },
  waiting: { mark: { icon: "background-waiting", tone: "3" }, label: () => t("state.waiting") },
  draft: { mark: { glyph: "ring" }, label: () => t("state.draft") },
  done: { mark: { glyph: "idle" }, label: () => t("state.done") },
};

const arrivals: Record<GlyphKind | "icon" | "none", SwapKind> = {
  warning: "pop",
  destructive: "pop",
  focus: "pop",
  plan: "pop",
  success: "pop",
  spin: "fade",
  ring: "fade",
  idle: "fade",
  icon: "fade",
  none: "fade",
};

export const stateLabel = (state: RowState) => states[state].label();

export function StatusGlyph(props: { state: RowState; plan?: boolean; identity?: string; testID?: string }) {
  const label = () => (props.plan ? t("sidebar.planReady") : stateLabel(props.state));
  const mark = (): Mark => (props.plan ? { glyph: "plan" } : states[props.state].mark);
  const glyph = (): GlyphKind | null => {
    const current = mark();
    return current && "glyph" in current ? current.glyph : null;
  };
  const icon = () => {
    const current = mark();
    return current && "icon" in current ? current : null;
  };
  const key = (): GlyphKind | "icon" | "none" => glyph() ?? (icon() ? "icon" : "none");
  return (
    <Swap value={glyph() ?? icon()?.icon ?? "none"} identity={props.identity} kind={() => arrivals[key()]}>
      <If
        when={glyph()}
        else={
          <View testID={props.testID} accessibilityLabel={label()} class="size-3.5 shrink-0 items-center justify-center">
            <If when={icon()}>{(current) => <Icon name={current().icon} size={14} tone={current().tone} />}</If>
          </View>
        }
      >
        {(kind) => <Glyph kind={kind()} label={label()} testID={props.testID} />}
      </If>
    </Swap>
  );
}

import { View } from "nsh";
import { t } from "nsh/i18n";
import { Glyph, type GlyphKind } from "../../ui/Glyph";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { Swap } from "../../ui/motion";
import type { Tone } from "../../ui/styles";
import type { RowState } from "./view";

type Mark = { glyph: GlyphKind; pulse?: boolean } | { icon: IconName; tone: Tone };

const states: Record<RowState, { mark: Mark | null; label: () => string }> = {
  attention: { mark: { glyph: "warning" }, label: () => t("state.attention") },
  error: { mark: { glyph: "destructive" }, label: () => t("state.error") },
  unread: { mark: { glyph: "fresh" }, label: () => t("state.unread") },
  working: { mark: { glyph: "focus", pulse: true }, label: () => t("state.working") },
  waiting: { mark: { icon: "background-waiting", tone: "3" }, label: () => t("state.waiting") },
  draft: { mark: { glyph: "ring" }, label: () => t("state.draft") },
  done: { mark: null, label: () => t("state.done") },
};

export const stateLabel = (state: RowState) => states[state].label();

export function StatusGlyph(props: { state: RowState; label?: string; plan?: boolean; needsYou?: boolean; identity?: string; testID?: string }) {
  const label = () => {
    if (props.label) return props.label;
    if (props.plan) return t("sidebar.planReady");
    if (props.needsYou) return t("state.needsYou");
    return stateLabel(props.state);
  };
  const mark = (): Mark | null => (props.plan ? states.attention.mark : states[props.state].mark);
  const dot = () => {
    const current = mark();
    return current && "glyph" in current ? current : null;
  };
  const glyph = (): GlyphKind | null => dot()?.glyph ?? null;
  const icon = () => {
    const current = mark();
    return current && "icon" in current ? current : null;
  };
  return (
    <Swap value={glyph() ?? icon()?.icon} identity={props.identity}>
      <If
        when={glyph()}
        else={
          <View testID={props.testID} accessibilityLabel={label()} class="size-4 shrink-0 items-center justify-center">
            <If when={icon()}>{(current) => <Icon name={current().icon} size={16} tone={current().tone} />}</If>
          </View>
        }
      >
        {(kind) => <Glyph kind={kind()} pulse={dot()?.pulse} label={label()} testID={props.testID} />}
      </If>
    </Swap>
  );
}

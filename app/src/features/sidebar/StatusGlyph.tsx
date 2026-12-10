import { View } from "nsh";
import { t } from "nsh/i18n";
import { Glyph, type GlyphKind } from "../../ui/Glyph";
import { Icon } from "../../ui/Icon";
import type { RowState } from "./view";

const states: Record<RowState, { glyph: GlyphKind | null; label: () => string }> = {
  attention: { glyph: "warning", label: () => t("state.attention") },
  error: { glyph: "destructive", label: () => t("state.error") },
  unread: { glyph: "focus", label: () => t("state.unread") },
  working: { glyph: null, label: () => t("state.working") },
  draft: { glyph: "ring", label: () => t("state.draft") },
  done: { glyph: "idle", label: () => t("state.done") },
};

export const stateLabel = (state: RowState) => states[state].label();

export function StatusGlyph(props: { state: RowState; plan?: boolean; testID?: string }) {
  const label = () => (props.plan ? t("sidebar.planReady") : stateLabel(props.state));
  return (
    <If
      when={props.plan ? "plan" : states[props.state].glyph}
      else={
        <View testID={props.testID} accessibilityLabel={label()} class="size-3.5 shrink-0 items-center justify-center">
          <Icon name="loader" size={14} tone="focus" />
        </View>
      }
    >
      {(kind) => <Glyph kind={kind()} label={label()} testID={props.testID} />}
    </If>
  );
}

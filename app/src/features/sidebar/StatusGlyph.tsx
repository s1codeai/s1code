import { t } from "nsh/i18n";
import { Glyph, type GlyphKind } from "../../ui/Glyph";
import type { RowState } from "./view";

const states: Record<RowState, { glyph: GlyphKind; label: () => string }> = {
  attention: { glyph: "warning", label: () => t("state.attention") },
  error: { glyph: "destructive", label: () => t("state.error") },
  unread: { glyph: "focus", label: () => t("state.unread") },
  working: { glyph: "matrix", label: () => t("state.working") },
  draft: { glyph: "ring", label: () => t("state.draft") },
  done: { glyph: "idle", label: () => t("state.done") },
};

export const stateLabel = (state: RowState) => states[state].label();

export function StatusGlyph(props: { state: RowState; plan?: boolean; testID?: string }) {
  return <Glyph kind={props.plan ? "plan" : states[props.state].glyph} label={props.plan ? t("sidebar.planReady") : stateLabel(props.state)} testID={props.testID} />;
}

import { View } from "nsh";
import { t } from "nsh/i18n";
import { Glyph, type GlyphKind } from "../../ui/Glyph";
import { Swap, type SwapKind } from "../../ui/motion";
import type { RowState } from "./view";

const states: Record<RowState, { glyph: GlyphKind | null; label: () => string }> = {
  attention: { glyph: "warning", label: () => t("state.attention") },
  error: { glyph: "destructive", label: () => t("state.error") },
  unread: { glyph: "focus", label: () => t("state.unread") },
  working: { glyph: null, label: () => t("state.working") },
  draft: { glyph: "ring", label: () => t("state.draft") },
  done: { glyph: "idle", label: () => t("state.done") },
};

const arrivals: Record<GlyphKind | "none", SwapKind> = {
  warning: "pop",
  destructive: "pop",
  focus: "pop",
  plan: "pop",
  success: "pop",
  spin: "fade",
  ring: "fade",
  idle: "fade",
  none: "fade",
};

export const stateLabel = (state: RowState) => states[state].label();

export function StatusGlyph(props: { state: RowState; plan?: boolean; identity?: string; testID?: string }) {
  const label = () => (props.plan ? t("sidebar.planReady") : stateLabel(props.state));
  const kind = (): GlyphKind | null => (props.plan ? "plan" : states[props.state].glyph);
  return (
    <Swap value={kind() ?? "none"} identity={props.identity} kind={(next) => arrivals[next as GlyphKind | "none"]}>
      <If when={kind()} else={<View testID={props.testID} accessibilityLabel={label()} class="size-3.5 shrink-0" />}>
        {(glyph) => <Glyph kind={glyph()} label={label()} testID={props.testID} />}
      </If>
    </Swap>
  );
}

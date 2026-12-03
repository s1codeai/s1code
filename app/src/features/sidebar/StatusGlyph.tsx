import { t } from "nsh/i18n";
import { Glyph, type GlyphKind } from "../../ui/Glyph";
import type { RowState } from "./view";

export function glyphOf(state: RowState): GlyphKind {
  switch (state) {
    case "attention":
      return "warning";
    case "error":
      return "destructive";
    case "unread":
      return "focus";
    case "working":
      return "matrix";
    case "draft":
      return "ring";
    default:
      return "idle";
  }
}

export function stateLabel(state: RowState): string {
  switch (state) {
    case "attention":
      return t("state.attention");
    case "error":
      return t("state.error");
    case "unread":
      return t("state.unread");
    case "working":
      return t("state.working");
    case "draft":
      return t("state.draft");
    default:
      return t("state.done");
  }
}

export function StatusGlyph(props: { state: RowState; plan?: boolean; testID?: string }) {
  return <Glyph kind={props.plan ? "plan" : glyphOf(props.state)} label={props.plan ? t("sidebar.planReady") : stateLabel(props.state)} testID={props.testID} />;
}

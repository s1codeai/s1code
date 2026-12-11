import { View } from "nsh";
import { t } from "nsh/i18n";
import { Glyph, type GlyphKind } from "../../ui/Glyph";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import type { Tone } from "../../ui/styles";
import type { RowState } from "./view";

type Mark = { glyph: GlyphKind } | { icon: IconName; tone: Tone };

const states: Record<RowState, { mark: Mark; label: () => string }> = {
  attention: { mark: { glyph: "warning" }, label: () => t("state.attention") },
  error: { mark: { glyph: "destructive" }, label: () => t("state.error") },
  unread: { mark: { glyph: "focus" }, label: () => t("state.unread") },
  working: { mark: { icon: "loader", tone: "focus" }, label: () => t("state.working") },
  waiting: { mark: { icon: "background-waiting", tone: "3" }, label: () => t("state.waiting") },
  draft: { mark: { glyph: "ring" }, label: () => t("state.draft") },
  done: { mark: { glyph: "idle" }, label: () => t("state.done") },
};

export const stateLabel = (state: RowState) => states[state].label();

export function StatusGlyph(props: { state: RowState; plan?: boolean; testID?: string }) {
  const label = () => (props.plan ? t("sidebar.planReady") : stateLabel(props.state));
  const mark = () => states[props.state].mark;
  const glyph = (): GlyphKind | null => {
    if (props.plan) return "plan";
    const current = mark();
    return "glyph" in current ? current.glyph : null;
  };
  const icon = () => {
    const current = mark();
    return "icon" in current ? current : null;
  };
  return (
    <If
      when={glyph()}
      else={
        <If when={icon()}>
          {(current) => (
            <View testID={props.testID} accessibilityLabel={label()} class="size-3.5 shrink-0 items-center justify-center">
              <Icon name={current().icon} size={14} tone={current().tone} />
            </View>
          )}
        </If>
      }
    >
      {(kind) => <Glyph kind={kind()} label={label()} testID={props.testID} />}
    </If>
  );
}

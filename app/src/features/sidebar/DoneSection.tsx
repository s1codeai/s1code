import { View } from "nsh";
import { t } from "nsh/i18n";
import { SectionBody, SectionHeader } from "./SectionHeader";
import { rowsMayMove } from "./shiftGuard";
import { doneListing, doneOpen, toggleDoneOpen } from "./view";
import { Rows } from "./WorkspaceSection";

export function DoneSection() {
  return (
    <If when={doneListing().roots.length > 0}>
      <View testID="done-section" class="w-full" onLayout={rowsMayMove}>
        <SectionHeader label={t("sidebar.done")} open={doneOpen()} count={doneListing().roots.length} testID="done-toggle" onToggle={toggleDoneOpen} />
        <SectionBody open={doneOpen()} count={doneListing().roots.length}>
          <Rows roots={doneListing().roots} all={doneListing().kin} />
        </SectionBody>
      </View>
    </If>
  );
}

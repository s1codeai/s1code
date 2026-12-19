import { computed, View } from "nsh";
import { t } from "nsh/i18n";
import { allThreads } from "../../store/session";
import { SectionBody, SectionHeader } from "./SectionHeader";
import { rowsMayMove } from "./shiftGuard";
import { doneOpen, doneThreads, toggleDoneOpen } from "./view";
import { Rows } from "./WorkspaceSection";

export function DoneSection() {
  const done = computed(() => doneThreads(allThreads()));
  return (
    <If when={done().roots.length > 0}>
      <View testID="done-section" class="w-full" onLayout={rowsMayMove}>
        <SectionHeader label={t("sidebar.archived")} open={doneOpen()} count={done().roots.length} testID="done-toggle" onToggle={toggleDoneOpen} />
        <SectionBody open={doneOpen()} count={done().roots.length}>
          <Rows roots={done().roots} all={done().kin} />
        </SectionBody>
      </View>
    </If>
  );
}

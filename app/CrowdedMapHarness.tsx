import { mount, Scroll, signal, View } from "nsh";
import { Window } from "nsh/desktop";
import { t } from "nsh/i18n";
import { availability, crowd, local, remote } from "./EnvironmentFixtures";
import { MachinesSection } from "./src/features/environments/MachinesSection";
import { restoreLocale } from "./src/i18n/locale";
import { restoreTheme } from "./src/ui/appearance";

restoreLocale();
restoreTheme();

const selected = signal("local");

export default mount(() => (
  <Window id="crowded-map-harness" title={t("app.title")}>
    <Scroll class="h-full bg-background" contentClass="items-center">
      <View class="w-full max-w-[760px] p-6">
        <MachinesSection machines={[local, ...remote, ...crowd]} cloud={[]} relayAvailability={availability} selected={selected()} onSelect={selected.set} />
      </View>
    </Scroll>
  </Window>
));

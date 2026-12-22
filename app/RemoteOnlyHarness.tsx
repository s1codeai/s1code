import { mount, Scroll, signal, View } from "nsh";
import { Window } from "nsh/desktop";
import { t } from "nsh/i18n";
import { availability, cloud, remote } from "./EnvironmentFixtures";
import { ComputerOff } from "./src/features/environments/LocalEnvironment";
import { MachinesSection } from "./src/features/environments/MachinesSection";
import { restoreLocale } from "./src/i18n/locale";
import { restoreTheme } from "./src/ui/appearance";

restoreLocale();
restoreTheme();

const selected = signal("studio");

export default mount(() => (
  <Window id="remote-only-harness" title={t("app.title")}>
    <Scroll class="h-full bg-background" contentClass="items-center">
      <View class="w-full max-w-[760px] gap-6 p-6">
        <View class="h-[240px] rounded-(--radius-card) bg-surface-1">
          <ComputerOff />
        </View>
        <MachinesSection machines={remote} cloud={cloud} relayAvailability={availability} selected={selected()} onSelect={selected.set} />
        <MachinesSection machines={[]} cloud={[]} relayAvailability={availability} selected="" onSelect={() => {}} />
      </View>
    </Scroll>
  </Window>
));

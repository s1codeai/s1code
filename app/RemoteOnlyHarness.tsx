import { mount, Scroll, View } from "nsh";
import { Window } from "nsh/desktop";
import { t } from "nsh/i18n";
import { availability, cloud, remote } from "./EnvironmentFixtures";
import { EnvironmentsSection } from "./src/features/environments/EnvironmentsSection";
import { ComputerOff } from "./src/features/environments/LocalEnvironment";
import { restoreLocale } from "./src/i18n/locale";
import { restoreTheme } from "./src/ui/appearance";
import { Button } from "./src/ui/Button";
import { SettingRow } from "./src/ui/Setting";

restoreLocale();
restoreTheme();

export default mount(() => (
  <Window id="remote-only-harness" title={t("app.title")}>
    <Scroll class="h-full bg-background" contentClass="items-center">
      <View class="w-full max-w-[760px] gap-6 p-6">
        <View class="h-[240px] rounded-(--radius-card) bg-surface-1">
          <ComputerOff />
        </View>
        <EnvironmentsSection
          remote={remote}
          cloud={cloud}
          relayAvailability={availability}
          localDetails={() => <SettingRow title={t("settings.env.thisMac")} testID="harness-local-details" />}
          add={<Button variant="outline" icon="plus" label={t("remote.add")} />}
        />
      </View>
    </Scroll>
  </Window>
));

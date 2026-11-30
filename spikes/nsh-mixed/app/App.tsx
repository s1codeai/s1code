import { effect, mount, View } from "nsh";
import { Window } from "nsh/desktop";
import { t } from "nsh/i18n";
import { Probe } from "s1-spike-native";
import { Composer } from "./src/features/Composer";
import { DiffPane } from "./src/features/DiffPane";
import { Header } from "./src/features/Header";
import { StatusBar } from "./src/features/StatusBar";
import { TimelinePane } from "./src/features/Timeline";
import { restoreLocale } from "./src/i18n/locale";

restoreLocale();

console.log(`[spike] boot rust=${Probe.buildTag()} target=${Probe.target()} at=${Date.now()}`);

function App() {
  effect(() => console.log(`[spike] i18n text=${t("probe.reload")} at=${Date.now()}`));
  return (
    <View class="flex-1 bg-background">
      <Header />
      <View class="flex-1 flex-row">
        <View class="flex-1">
          <TimelinePane />
          <Composer />
        </View>
        <DiffPane />
      </View>
      <StatusBar />
    </View>
  );
}

mount(() => <Window id="main">{App}</Window>);

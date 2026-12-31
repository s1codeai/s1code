import { mount, signal, View } from "nsh";
import { Window } from "nsh/desktop";
import { t } from "nsh/i18n";
import { Button } from "./src/ui/Button";
import { Markdown } from "./src/ui/Markdown";
import { Txt } from "./src/ui/Txt";

const labels = { word: "Word", code: "Code", finish: "Finish" };
const CODE = Array.from({ length: 16 }, (_, index) => `let value_${index} = compute(${index});`).join("\n");

const text = signal("word 1");
const streaming = signal(true);

mount(() => (
  <Window id="stream" title={t("app.title")}>
    <View class="w-full items-start p-4">
      <Button label={labels.word} testID="add-word" onPress={() => text.set(`word ${Number(text().slice(5)) + 1}`)} />
      <Button label={labels.code} testID="add-code" onPress={() => text.set(`\`\`\`rust\n${CODE}`)} />
      <Button label={labels.finish} testID="finish" onPress={() => streaming.set(false)} />
      <View class="w-full gap-4" testID="answer">
        <Markdown text={text()} streaming={streaming()} testID="stream" />
        <Txt testID="below">{labels.finish}</Txt>
      </View>
    </View>
  </Window>
));

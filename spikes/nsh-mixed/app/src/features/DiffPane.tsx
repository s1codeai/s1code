import { Text, View } from "nsh";
import { DiffView } from "nsh/base";
import { t } from "nsh/i18n";
import { Fixtures } from "s1-spike-native";

const lines = 2000;
const pair = Fixtures.diff(lines);

export function DiffPane() {
  return (
    <View class="w-[44%] border-l border-line-1">
      <Text class="px-4 py-2 text-[12px] leading-[16px] text-text-3">{t("diff.title", { lines })}</Text>
      <DiffView
        testID="diff"
        oldValue={pair.old}
        newValue={pair.new}
        language="rust"
        layout="unified"
        expandAll
        fontSize={12}
        lineHeight={19}
        class="flex-1"
      />
    </View>
  );
}

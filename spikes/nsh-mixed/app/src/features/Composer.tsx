import { signal, Text, View } from "nsh";
import { Input } from "nsh/base";
import { t } from "nsh/i18n";
import { Button } from "../ui/Button";

export function Composer() {
  const draft = signal("");
  const composing = signal("");
  return (
    <View class="mx-6 mb-3 gap-2 rounded-(--radius-input) border border-line-2 bg-raised px-3.5 pt-3 pb-2">
      <Input
        testID="composer"
        value={draft()}
        onChange={({ value }) => draft.set(value)}
        onCompositionChange={({ composing: active, text }) => {
          composing.set(active ? text : "");
          console.log(`[spike] ime composing=${active} text=${text}`);
        }}
        multiline
        autoCorrect={false}
        placeholder={t("composer.placeholder")}
        class="min-h-[44px] max-h-40 text-[15px] leading-6 text-text-1 placeholder:text-text-4 caret-text-1"
      />
      <View class="flex-row items-center justify-between">
        <Text testID="composer-state" class="text-[12px] leading-[16px] text-text-4">
          {composing() ? t("composer.composing", { text: composing() }) : t("composer.committed", { count: draft().length })}
        </Text>
        <Button
          testID="send"
          variant="solid"
          label={t("composer.send")}
          disabled={!draft().trim()}
          onPress={() => {
            console.log(`[spike] send length=${draft().length}`);
            draft.set("");
          }}
        />
      </View>
    </View>
  );
}

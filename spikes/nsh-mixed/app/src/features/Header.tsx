import { signal, Text, token, View } from "nsh";
import { t } from "nsh/i18n";
import { chooseLocale, localeChoice } from "../i18n/locale";
import {
  choosePayload,
  chooseRate,
  loadOlder,
  payloadChoice,
  rateChoice,
  resetTimeline,
  startStream,
  stopStream,
  streamInfo,
} from "../store/spike";
import { Button } from "../ui/Button";
import { Dialog } from "../ui/Dialog";
import { Menu, MenuItem, MenuLabel, MenuSeparator, MenuTrigger, Submenu } from "../ui/Menu";

function FadingTitle() {
  return (
    <View
      testID="title"
      class="w-[260px] overflow-hidden"
      style={{ maskImage: `linear-gradient(to right, ${token("ink")} 70%, transparent)` }}
    >
      <Text class="line-clamp-1 text-clip text-[13px] leading-[18px] font-medium text-text-1">{t("app.title")}</Text>
    </View>
  );
}

function RunState() {
  return (
    <Text
      testID="run-state"
      class="text-[13px] leading-[18px] text-text-3"
      classList={{ "animate-pulse": streamInfo().running }}
    >
      {streamInfo().running ? t("step.running") : t("step.idle")}
    </Text>
  );
}

function OptionsMenu() {
  return (
    <Menu trigger={<MenuTrigger testID="options" label={t("header.options")} />}>
      <MenuLabel label={t("menu.language")} />
      <MenuItem testID="lang-en" radio checked={localeChoice() === "en"} label={t("language.en")} onSelect={() => chooseLocale("en")} />
      <MenuItem testID="lang-zh" radio checked={localeChoice() === "zh-CN"} label={t("language.zh")} onSelect={() => chooseLocale("zh-CN")} />
      <MenuItem testID="lang-system" radio checked={localeChoice() === "system"} label={t("language.system")} onSelect={() => chooseLocale("system")} />
      <MenuSeparator />
      <MenuLabel label={t("menu.payload")} />
      <MenuItem
        radio
        keepOpen
        checked={payloadChoice() === "delta"}
        label={t("menu.payloadDelta")}
        description={t("menu.payloadHint")}
        onSelect={() => choosePayload("delta")}
      />
      <MenuItem radio keepOpen checked={payloadChoice() === "full"} label={t("menu.payloadFull")} onSelect={() => choosePayload("full")} />
      <Submenu label={t("menu.rate", { rate: rateChoice() })}>
        <Each of={[30, 60, 120]}>
          {(value) => (
            <MenuItem radio checked={rateChoice() === value()} label={t("menu.rate", { rate: value() })} onSelect={() => chooseRate(value())} />
          )}
        </Each>
      </Submenu>
      <MenuSeparator />
      <MenuItem disabled label={t("menu.disabledItem")} />
      <MenuLabel label={t("menu.footer")} />
    </Menu>
  );
}

export function Header() {
  const dialogOpen = signal(false);
  return (
    <View class="h-12 flex-row items-center gap-3 border-b border-line-1 px-4">
      <FadingTitle />
      <RunState />
      <View class="flex-1" />
      <OptionsMenu />
      <Button testID="start" variant="solid" label={t("header.start")} onPress={() => startStream("thread")} />
      <Button testID="start-task" variant="outline" label={t("header.startTask")} onPress={() => startStream("task")} />
      <Button testID="stop" label={t("header.stop")} disabled={!streamInfo().running} onPress={stopStream} />
      <Button testID="load-older" label={t("header.loadOlder")} onPress={() => loadOlder("button")} />
      <Button testID="about" label={t("header.about")} selected={dialogOpen()} onPress={() => dialogOpen.set(true)} />
      <Dialog
        testID="dialog"
        open={dialogOpen()}
        title={t("dialog.title")}
        onOpenChange={(open) => dialogOpen.set(open)}
        footer={
          <>
            <Button testID="dialog-cancel" label={t("dialog.cancel")} onPress={() => dialogOpen.set(false)} />
            <Button
              testID="dialog-confirm"
              variant="solid"
              label={t("dialog.confirm")}
              onPress={() => {
                resetTimeline();
                dialogOpen.set(false);
              }}
            />
          </>
        }
      >
        <Text class="text-[13px] leading-[20px] text-text-2">{t("dialog.body")}</Text>
      </Dialog>
    </View>
  );
}

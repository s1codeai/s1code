import { Image, View } from "nsh";
import { t } from "nsh/i18n";
import { Txt } from "./Txt";
import mark from "../../assets/logo/mark.svg";

export function AppMark() {
  return (
    <View class="size-9 items-center justify-center rounded-[9px] bg-ink">
      <Image src={mark} class="size-[26px] tint-on-ink" />
    </View>
  );
}

export function LogoMark(props: { testID?: string; symbolOnly?: boolean }) {
  return (
    <View testID={props.testID} class="shrink-0 flex-row items-center">
      <Image src={mark} class="size-4 shrink-0 tint-fg-1" />
      <If when={!props.symbolOnly}><Txt size="small" weight="semibold">{t("chrome.wordmark")}</Txt></If>
    </View>
  );
}

import { Image, Text, View } from "nsh";
import { t } from "nsh/i18n";
import inline from "../../assets/logo/mark-inline.svg";
import mark from "../../assets/logo/mark.svg";

export const WORDMARK_WIDTH = 56;

export function AppMark() {
  return (
    <View class="size-9 items-center justify-center rounded-[9px] bg-ink">
      <Image src={mark} class="size-[26px] tint-on-ink" />
    </View>
  );
}

export function LogoMark(props: { testID?: string; symbolOnly?: boolean }) {
  return (
    <View testID={props.testID} accessibilityLabel={t("chrome.wordmark")} class="h-5 shrink-0 flex-row items-center self-start">
      <If when={!props.symbolOnly} else={<Image src={mark} class="size-[13px] shrink-0 tint-fg-1" />}>
        <Image src={inline} class="mb-px mr-[2px] size-[11px] shrink-0 tint-fg-1" />
        <Text class="shrink-0 text-[13px] leading-5 font-semibold text-fg-1">{t("chrome.wordmark.product")}</Text>
      </If>
    </View>
  );
}

export function ToolMark() {
  return <Image src={mark} class="size-[13px] shrink-0 tint-fg-3" />;
}

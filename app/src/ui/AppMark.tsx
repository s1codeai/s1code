import { Image, Text, View } from "nsh";
import { t } from "nsh/i18n";
import inline from "../../assets/logo/mark-inline.svg";
import mark from "../../assets/logo/mark.svg";

export function AppMark(props: { small?: boolean }) {
  return (
    <View class="items-center justify-center bg-ink" classList={{ "size-9 rounded-(--radius-box)": !props.small, "size-7 rounded-(--radius-row)": props.small === true }}>
      <Image src={mark} class="tint-on-ink" classList={{ "size-[26px]": !props.small, "size-5": props.small === true }} />
    </View>
  );
}

export function LogoMark(props: { testID?: string }) {
  return (
    <View testID={props.testID} accessibilityLabel={t("chrome.wordmark")} class="h-5 shrink-0 flex-row items-center self-start">
      <Image src={inline} class="mb-px mr-[2px] size-[11px] shrink-0 tint-fg-1" />
      <Text class="shrink-0 text-[13px] leading-5 font-semibold text-fg-1">{t("chrome.wordmark.product")}</Text>
    </View>
  );
}

export function ToolMark() {
  return <Image src={mark} class="size-[13px] shrink-0 tint-fg-3" />;
}

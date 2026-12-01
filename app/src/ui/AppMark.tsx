import { Image, View } from "nsh";
import mark from "../../assets/logo/mark.svg";

export function AppMark() {
  return (
    <View class="size-9 items-center justify-center rounded-[9px] bg-ink">
      <Image src={mark} class="size-[26px] tint-on-ink" />
    </View>
  );
}

export function LogoMark(props: { testID?: string }) {
  return <Image testID={props.testID} src={mark} class="size-4 shrink-0 tint-fg-1" />;
}

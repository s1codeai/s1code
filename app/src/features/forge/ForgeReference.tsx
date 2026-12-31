import { openUrl, View } from "nsh";
import { t } from "nsh/i18n";
import { Pressable } from "../../ui/Pressable";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";

export function ForgeReference(props: { url: string; repository: string; number: string; testID: string }) {
  return <Pressable shape="link" opensUrl label={t("pr.openOnGitHub")} testID={props.testID}
    tooltip={<Tip label={t("pr.openOnGitHub")} detail={props.repository} />} onPress={() => { if (/^https?:\/\//i.test(props.url)) void openUrl(props.url); }}>
    <View class="min-w-0 shrink flex-row items-center gap-1.5">
      <Txt size="small" tone="3" hoverTone="2" lines={1} shrink>{props.repository}</Txt>
      <Txt size="small" weight="medium" tone="2" tabular>{props.number}</Txt>
    </View>
  </Pressable>;
}

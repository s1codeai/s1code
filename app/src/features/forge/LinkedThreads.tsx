import { computed } from "nsh";
import { t } from "nsh/i18n";
import { linkedForgeThreads } from "../../store/forge";
import { allThreads, environments } from "../../store/session";
import type { ForgeListKind, ForgeTargetView } from "../../store/types";
import { Button } from "../../ui/Button";
import { openSearch } from "../search/SearchPalette";

export function useLinkedForgeThreads(kind: () => ForgeListKind, target: () => ForgeTargetView) {
  return computed(() => {
    allThreads();
    environments();
    return linkedForgeThreads(kind(), target());
  });
}

export function LinkedThreadsButton(props: { count: number; url: string }) {
  return <If when={props.count > 0}>
    <Button size="small" label={t("forge.linkedThreads", { count: props.count })} icon="chat"
      testID="forge-open-thread" onPress={() => openSearch(props.url)} />
  </If>;
}

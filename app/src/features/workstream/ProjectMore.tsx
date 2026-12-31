import { View } from "nsh";
import { t } from "nsh/i18n";
import type { ThreadView } from "../../store/types";
import { isNarrow } from "../../ui/layout";
import { Menu, MenuIconTrigger } from "../../ui/Menu";
import { threadFailure } from "../sidebar/view";
import { WorkstreamMenu } from "./WorkstreamMenu";

export function ProjectMore(props: { thread: ThreadView }) {
  return (
    <If when={isNarrow()}>
      <View class="flex-1" />
      <Menu label={t("thread.more")} align="end" failure={threadFailure(props.thread)} trigger={<MenuIconTrigger icon="more" testID="project-more" />}>
        <WorkstreamMenu thread={props.thread} renameIn="title" />
      </Menu>
    </If>
  );
}

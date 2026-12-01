import { View } from "nsh";
import { t } from "nsh/i18n";
import { currentItemIds, currentThread, freshContext, item, source, startScene } from "../../store/client";
import { Tip } from "../../ui/Tip";
import { DiffCounts } from "./FileList";
import { fileChanges } from "./rows";
import { IconButton } from "../../ui/IconButton";
import { isNarrow } from "../../ui/layout";
import { Menu, MenuIconTrigger, MenuItem, MenuNote, MenuSeparator } from "../../ui/Menu";
import { Pressable } from "../../ui/Pressable";
import { TitleBar, TitleLabel } from "../../ui/TitleBar";
import { reportAsync } from "../shell/feedback";
import { ThreadMenu } from "../sidebar/ThreadMenu";
import { openWorkbench, setDrawerOpen, toggleWorkbench, workbenchTab } from "../shell/state";

function titleText(): string {
  const thread = currentThread();
  if (!thread) return t("thread.none");
  return thread.title || t("thread.untitled");
}

function MoreMenu() {
  return (
    <Menu
      testID="more-menu"
      label={t("top.more")}
      align="end"
      trigger={<MenuIconTrigger icon="more" testID="more-menu" />}
    >
      <If when={source() === "scene"}>
        <MenuItem testID="menu-replay" icon="replay" label={t("scene.replay")} description={t("scene.replayHint")} onSelect={() => startScene("live")} />
        <MenuItem
          testID="menu-replay-manual"
          icon="replay"
          label={t("scene.replayManual")}
          description={t("scene.replayManualHint")}
          onSelect={() => startScene("manual")}
        />
        <MenuItem testID="menu-final" icon="arrow-down" label={t("scene.jumpToEnd")} onSelect={() => startScene("final")} />
        <MenuSeparator />
      </If>
      <MenuItem
        testID="menu-fresh"
        icon="refresh"
        label={t("more.freshContext")}
        description={t("more.freshContextHint")}
        disabled={source() !== "live"}
        onSelect={() => reportAsync(freshContext())}
      />
      <If when={currentThread()}>
        {(thread) => (
          <>
            <MenuSeparator />
            <ThreadMenu thread={thread()} />
          </>
        )}
      </If>
      <If when={source() === "scene"}>
        <MenuNote text={t("scene.note")} />
      </If>
    </Menu>
  );
}

function ChangesButton() {
  const changes = () => fileChanges(currentItemIds().map((id) => item(id)).filter((value) => value !== undefined));
  const totals = () => changes().reduce((sum, file) => ({ added: sum.added + file.added, removed: sum.removed + file.removed }), { added: 0, removed: 0 });
  return (
    <If when={changes().length > 0}>
      <Pressable
        testID="chip-changes"
        label={t("chip.changes")}
        shape="chip"
        selected={workbenchTab() === "changes"}
        tooltip={<Tip label={t("chip.changes")} placement="bottom" />}
        onPress={() => (workbenchTab() === "changes" ? toggleWorkbench() : openWorkbench("changes", changes()[0]?.path))}
      >
        <DiffCounts added={totals().added} removed={totals().removed} />
      </Pressable>
    </If>
  );
}

export function Topbar() {
  return (
    <TitleBar>
      <If when={isNarrow()}>
        <IconButton icon="menu" iconSize={18} label={t("top.openSidebar")} onPress={() => setDrawerOpen(true)} testID="open-drawer" />
      </If>
      <TitleLabel testID="thread-title" text={titleText()} />
      <View class="flex-1" />
      <ChangesButton />
      <MoreMenu />
      <IconButton
        icon="panel"
        label={t("top.workbench")}
        selected={workbenchTab() !== null}
        onPress={toggleWorkbench}
        testID="toggle-workbench"
      />
    </TitleBar>
  );
}

import { View } from "nsh";
import { t } from "nsh/i18n";
import { currentItemIds, currentThread, freshContext, item, source, startScene } from "../../store/client";
import { Button as BaseButton } from "nsh/base";
import { Tip } from "../../ui/Tip";
import { DiffCounts } from "./FileList";
import { fileChanges } from "./rows";
import { reportAsync } from "../composer/Composer";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { isNarrow } from "../../ui/layout";
import { Menu, MenuItem, MenuNote, MenuSeparator } from "../../ui/Menu";
import { TitleBar } from "../../ui/TitleBar";
import { Txt } from "../../ui/Txt";
import { archiveWithConfirm } from "../shell/archive";
import { openWorkbench, setDrawerOpen, toggleWorkbench, workbenchTab } from "../shell/state";

function Title() {
  return (
    <View class="h-[30px] min-w-0 shrink flex-row items-center rounded-lg border border-line-1 bg-surface-2 px-2.5">
      <Txt lines={1} shrink testID="thread-title">
        {currentThread()?.title ?? t("thread.none")}
      </Txt>
    </View>
  );
}

function MoreMenu() {
  return (
    <Menu
      testID="more-menu"
      label={t("top.more")}
      align="end"
      trigger={
        <View
          testID="more-menu"
          class="group size-7 items-center justify-center rounded-(--radius-row) hover:bg-surface-2 aria-expanded:bg-surface-3"
        >
          <Icon name="more" tone="3" hoverTone="1" />
        </View>
      }
    >
      <If when={source() === "scene"}>
        <MenuItem testID="menu-replay" label={t("scene.replay")} description={t("scene.replayHint")} onSelect={() => startScene("live")} />
        <MenuItem
          testID="menu-replay-manual"
          label={t("scene.replayManual")}
          description={t("scene.replayManualHint")}
          onSelect={() => startScene("manual")}
        />
        <MenuItem testID="menu-final" label={t("scene.jumpToEnd")} onSelect={() => startScene("final")} />
        <MenuSeparator />
      </If>
      <MenuItem
        testID="menu-fresh"
        label={t("more.freshContext")}
        description={t("more.freshContextHint")}
        disabled={source() !== "live"}
        onSelect={() => reportAsync(freshContext())}
      />
      <MenuItem label={t("more.rename")} disabled />
      <MenuItem testID="menu-archive" label={t("more.archive")} disabled={source() !== "live"} onSelect={() => void archiveWithConfirm()} />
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
      <BaseButton
        testID="chip-changes"
        accessibilityLabel={t("chip.changes")}
        selected={workbenchTab() === "changes"}
        tooltip={<Tip label={t("chip.changes")} placement="bottom" />}
        onPress={() => (workbenchTab() === "changes" ? toggleWorkbench() : openWorkbench("changes", changes()[0]?.path))}
        class="h-7 flex-row items-center rounded-(--radius-row) px-2 transition-colors duration-100 hover:bg-surface-2 active:bg-surface-3 selected:bg-surface-3"
      >
        <DiffCounts added={totals().added} removed={totals().removed} />
      </BaseButton>
    </If>
  );
}

export function Topbar() {
  return (
    <TitleBar>
      <If when={isNarrow()}>
        <IconButton icon="menu" iconSize={18} label={t("top.openSidebar")} onPress={() => setDrawerOpen(true)} testID="open-drawer" />
      </If>
      <Title />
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

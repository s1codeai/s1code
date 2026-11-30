import { View } from "nsh";
import { t } from "nsh/i18n";
import { approvals, archiveThread, currentThread, freshContext, source, startScene } from "../../store/client";
import { reportAsync } from "../composer/Composer";
import { Chip } from "../../ui/Button";
import { Glyph } from "../../ui/Glyph";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { isNarrow } from "../../ui/layout";
import { Menu, MenuItem, MenuNote, MenuSeparator } from "../../ui/Menu";
import { TitleBar } from "../../ui/TitleBar";
import { Txt } from "../../ui/Txt";
import { setApprovalsOpen, setDrawerOpen, toggleWorkbench, workbenchTab } from "../shell/state";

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
      <MenuItem testID="menu-archive" label={t("more.archive")} disabled={source() !== "live"} onSelect={() => reportAsync(archiveThread())} />
      <If when={source() === "scene"}>
        <MenuNote text={t("scene.note")} />
      </If>
    </Menu>
  );
}

export function Topbar() {
  const pending = () => approvals().length;
  return (
    <TitleBar>
      <If when={isNarrow()}>
        <IconButton icon="menu" iconSize={18} label={t("top.openSidebar")} onPress={() => setDrawerOpen(true)} testID="open-drawer" />
      </If>
      <Title />
      <View class="flex-1" />
      <If when={isNarrow() && pending() > 0}>
        <Chip accessibilityLabel={t("nav.approvals")} onPress={() => setApprovalsOpen(true)} testID="top-approvals">
          <Glyph kind="warning" />
          <Txt tabular>{String(pending())}</Txt>
        </Chip>
      </If>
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

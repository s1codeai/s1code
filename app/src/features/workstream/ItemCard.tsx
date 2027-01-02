import { Image, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { nearView } from "../../lib/near";
import { bridged } from "../../lib/reactive";
import { assetResource, coverResource, fileKey, filePath, type FileSubject } from "../../store/assets";
import type { ThreadView, WorkstreamFileView } from "../../store/types";
import { ControlRow } from "../../ui/ControlRow";
import { FailureMark, failureSlot } from "../../ui/failure";
import { FileIcon } from "../../ui/FileIcon";
import { Icon } from "../../ui/Icon";
import { PageShown } from "../../ui/KeptPages";
import { isNarrow } from "../../ui/layout";
import { ContextMenu } from "../../ui/Menu";
import { PlayMark } from "../../ui/PlayMark";
import { Pressable } from "../../ui/Pressable";
import { rowHold, RowHold } from "../../ui/RowHold";
import { SkeletonBar } from "../../ui/Skeleton";
import { steadyImage } from "../../ui/steadyImage";
import { itemFrame } from "../../ui/styles";
import { Txt } from "../../ui/Txt";
import { baseName } from "../thread/paths";
import { FileMenuItems, FileMore, NameEditor, stamp } from "./FileActions";
import { pictureKind, type PictureKind } from "./files";
import { projectFile } from "./viewer";

export type CardSize = "chat" | "pair" | "shelf";

const heights: Record<CardSize, number> = { chat: 212, pair: 104, shelf: 104 };

const looks: Record<PictureKind, { cover: boolean; fit: string }> = {
  html: { cover: true, fit: "absolute inset-x-0 top-0 aspect-[3/2]" },
  image: { cover: false, fit: "h-full w-full object-contain" },
  video: { cover: true, fit: "h-full w-full object-contain" },
};

const nameOf = (subject: FileSubject) => baseName(filePath(subject));

export function Shot(props: { subject: FileSubject; shape: PictureKind; fill?: boolean }) {
  const { shape } = props;
  const { cover, fit } = looks[shape];
  const { near, ref, onLayout } = nearView();
  const shown = PageShown();
  const subject = bridged(() => near() ? props.subject : null, () => !shown());
  const picture = (cover ? coverResource : assetResource)(subject);
  const steady = steadyImage(() => fileKey(props.subject), () => picture.value()?.url);
  return (
    <View ref={ref} onLayout={onLayout} class="h-full w-full items-center justify-center">
      <If when={picture.value()} else={
        <If when={picture.value() === null} else={<SkeletonBar class="absolute left-3 top-3 h-3 w-24" />}><FileIcon path={nameOf(props.subject)} size={24} /></If>
      }>
        {(asset) => <Image testID={`item-${shape}`} src={asset().url} placeholder={steady.placeholder()} onLoad={steady.done} accessibilityLabel={nameOf(props.subject)} class={props.fill ? "h-full w-full object-cover object-top" : fit} />}
      </If>
      <If when={shape === "video" && !props.fill && picture.value()}><View class="absolute inset-0 items-center justify-center"><PlayMark /></View></If>
    </View>
  );
}

export type ItemCardProps = {
  project: ThreadView;
  path: string;
  file?: string;
  entry?: WorkstreamFileView;
  missing?: boolean;
  size: CardSize;
  testID: string;
  onOpen: () => void;
};

export const shownName = (path: string) => baseName(path).replace(/\.html?$/i, "");

export function ItemCard(props: ItemCardProps) {
  const failure = failureSlot();
  const hold = rowHold();
  const renaming = signal(false);
  const kind = () => (props.missing ? undefined : pictureKind(props.path));
  const covered = () => !isNarrow();
  const tight = () => props.size === "pair" && isNarrow();
  const shelved = () => (props.size === "shelf" && props.entry ? acted(props.entry) : undefined);
  const acted = (file: WorkstreamFileView) => ({ project: props.project, file, onRename: (on: boolean) => renaming.set(on) });
  const shots = () => {
    const shape = kind();
    return props.file && shape ? [{ shape, subject: projectFile(props.project, props.file, props.entry?.modifiedAt) }] : [];
  };
  const picture = () => (
    <View class="w-full overflow-hidden bg-surface-1" style={{ height: heights[props.size] }}>
      <Each of={shots()} key={({ subject }) => fileKey(subject)}>
        {(shot) => <Shot shape={shot().shape} subject={shot().subject} />}
      </Each>
    </View>
  );
  const caption = () => (
    <View class="w-full flex-row items-center gap-2 px-3" classList={{ "h-9 border-t border-line-1": !!kind(), "h-11": !kind() }}>
      <FileIcon path={props.path} size={16} />
      <Txt lines={1} grow>{shownName(props.path)}</Txt>
      <FailureMark slot={failure} />
      <If when={props.entry?.pinned}><Icon name="pin" size={14} tone="3" /></If>
      <If when={!props.missing} else={<Txt size="small" tone="3">{t("feed.fileGone")}</Txt>}>
        <View class="shrink-0" classList={{ "group-hover:opacity-0 group-focus-within:opacity-0": !!shelved() && covered(), "opacity-0": !!shelved() && covered() && hold.pinned() }}>
          <Txt size="small" tone="4" lines={1} tabular>{props.entry && !tight() ? stamp(props.entry.modifiedAt) : ""}</Txt>
        </View>
      </If>
    </View>
  );
  const face = () => (
    <View class={`group relative w-full overflow-hidden ${itemFrame}`}>
      <If when={!renaming()} else={<View class="h-9 w-full justify-center px-2"><If when={props.entry}>{(file) => <NameEditor {...acted(file())} />}</If></View>}>
        <Pressable shape="item" label={shownName(props.path)} disabled={props.missing} testID={props.testID} onPress={props.onOpen}>
          <If when={kind()}>{picture()}</If>
          {caption()}
        </Pressable>
        <If when={shelved()}>
          {(file) => (
            <View class="absolute bottom-0 right-1.5 h-9 justify-center">
              <RowHold hold={hold}>
                <ControlRow height={24} class={covered() && !hold.pinned() ? "opacity-0 focus-within:opacity-100 group-hover:opacity-100" : ""}>
                  <FileMore {...file()} failure={failure} />
                </ControlRow>
              </RowHold>
            </View>
          )}
        </If>
      </If>
    </View>
  );
  return (
    <If when={props.entry} else={face()}>
      {(file) => <ContextMenu failure={failure} trigger={<View class="w-full">{face()}</View>}><FileMenuItems {...acted(file())} /></ContextMenu>}
    </If>
  );
}

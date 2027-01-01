import { Image, signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { nearView } from "../../lib/near";
import { assetResource, fileKey, filePath, type FileSubject } from "../../store/assets";
import type { ThreadView, WorkstreamFileView } from "../../store/types";
import { ControlRow } from "../../ui/ControlRow";
import { FailureMark, failureSlot } from "../../ui/failure";
import { FileIcon } from "../../ui/FileIcon";
import { Icon } from "../../ui/Icon";
import { isNarrow } from "../../ui/layout";
import { ContextMenu } from "../../ui/Menu";
import { Pressable } from "../../ui/Pressable";
import { AssetFrame } from "../../ui/RenderFrame";
import { rowHold, RowHold } from "../../ui/RowHold";
import { SkeletonBar } from "../../ui/Skeleton";
import { steadyImage } from "../../ui/steadyImage";
import { itemFrame } from "../../ui/styles";
import { Txt } from "../../ui/Txt";
import { VideoPlayer } from "../../ui/VideoPlayer";
import { baseName } from "../thread/paths";
import { FileMenuItems, FileMore, NameEditor, stamp } from "./FileActions";
import { pictureKind, type PictureKind } from "./files";
import { projectFile } from "./viewer";

export type CardSize = "chat" | "pair" | "post" | "shelf";

const sizes: Record<CardSize, { height: number; scale: number }> = {
  chat: { height: 212, scale: 0.62 },
  pair: { height: 104, scale: 0.4 },
  post: { height: 178, scale: 0.52 },
  shelf: { height: 104, scale: 0.32 },
};

type PictureProps = { subject: FileSubject; size: CardSize };

const nameOf = (subject: FileSubject) => baseName(filePath(subject));

function Page(props: PictureProps) {
  const width = signal(0);
  const { near, ref, onLayout } = nearView();
  const page = assetResource(() => near() ? props.subject : null);
  const look = () => sizes[props.size];
  return (
    <View ref={ref} class="pointer-events-none h-full w-full" onLayout={({ bounds }) => { width.set(bounds.size.width); onLayout(); }}>
      <If when={width() > 0 ? page.value() : undefined} else={<If when={page.value() === undefined}><SkeletonBar class="m-3 h-3 w-24" /></If>}>
        {(asset) => (
          <View class="absolute left-0 top-0" style={{ width: width() / look().scale, height: look().height / look().scale, transform: [{ scale: look().scale }], transformOrigin: "0 0" }}>
            <AssetFrame url={asset().url} name={nameOf(props.subject)} html onError={() => undefined} />
          </View>
        )}
      </If>
    </View>
  );
}

function Picture(props: PictureProps) {
  const image = assetResource(() => props.subject);
  const steady = steadyImage(() => fileKey(props.subject), () => image.value()?.url);
  return <If when={image.value()}>{(asset) => <Image src={asset().url} placeholder={steady.placeholder()} onLoad={steady.done} accessibilityLabel={nameOf(props.subject)} class="h-full w-full object-contain" />}</If>;
}

function Clip(props: PictureProps) {
  const video = assetResource(() => props.subject);
  return <If when={video.value()}>{(asset) => <VideoPlayer src={asset().url} place={fileKey(props.subject)} paused muted label={nameOf(props.subject)} />}</If>;
}

const pictures: Record<PictureKind, (props: PictureProps) => JSX.Element> = { html: Page, image: Picture, video: Clip };

function Shot(props: PictureProps & { shape: PictureKind }) {
  return pictures[props.shape](props);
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
    <View class="w-full overflow-hidden bg-surface-1" style={{ height: sizes[props.size].height }}>
      <Each of={shots()} key={({ subject }) => fileKey(subject)}>
        {(shot) => <Shot shape={shot().shape} subject={shot().subject} size={props.size} />}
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
      <If when={kind() === "video"}>{picture()}</If>
      <If when={!renaming()} else={<View class="h-9 w-full justify-center px-2"><If when={props.entry}>{(file) => <NameEditor {...acted(file())} />}</If></View>}>
        <Pressable shape="item" label={shownName(props.path)} disabled={props.missing} testID={props.testID} onPress={props.onOpen}>
          <If when={kind() && kind() !== "video"}>{picture()}</If>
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

import { Image, openUrl, resource, signal, View, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { desktopText } from "../../i18n/locale";
import { task, watch } from "../../lib/reactive";
import { copyFeedback, reportAsync } from "../../shared/feedback";
import { failureText } from "../../shared/failures";
import { browserPane, openAssetPanel, openBrowserPane, openFileInWorkbench, showsOwnPage, workbenchPanes } from "../../shared/panes";
import { assetResource, fileAction, fileKey, fileKind, filePath, fileText, type FileSubject } from "../../store/assets";
import { nativeBrowser } from "../../store/browser";
import { currentEnvId, currentThreadId } from "../../store/selection";
import { threadOf } from "../../store/session";
import type { AssetView, PreviewKind } from "../../store/types";
import { AudioPreview } from "../../ui/AudioPreview";
import { Button } from "../../ui/Button";
import { CodeView } from "../../ui/CodeView";
import { FileIcon } from "../../ui/FileIcon";
import { IconButton, MicroButton } from "../../ui/IconButton";
import { LargeImage } from "../../ui/ImagePreview";
import { steadyImage } from "../../ui/steadyImage";
import { MermaidBlock } from "../../ui/Mermaid";
import { PanelBar, PanelNote } from "../../ui/PanelBar";
import { AssetFrame } from "../../ui/RenderFrame";
import { PageReady, ResultPane, type ReaderPage, type ResultHost } from "../../ui/Result";
import { Skeleton, SkeletonBar } from "../../ui/Skeleton";
import { Txt } from "../../ui/Txt";
import { VideoPlayer } from "../../ui/VideoPlayer";
import { type FailureSlot } from "../../ui/failure";
import { formatBytes } from "../workbench/fileTree";
import { isMarkdown, markdownRendered } from "../workbench/files";
import { TextItems } from "../workbench/SelectionMenu";
import { DocumentScroll, FileMarkdown, MarkdownToggle } from "./FileMarkdown";
import { baseName } from "./paths";

export type { AttachmentSubject, FileSubject, WorkspaceSubject } from "../../store/assets";

type Area = { width: number; height: number };

export type OpenFileRequest = {
  host: ResultHost | null;
  subject: FileSubject;
  testID: string;
  trigger?: ViewRef;
  gallery?: FileSubject[];
};

export function fileName(subject: FileSubject) {
  return subject.kind === "workspace" ? baseName(subject.path) : subject.attachment.name;
}

export function typeSize(name: string, size: number, mime: string) {
  const dot = name.lastIndexOf(".");
  const type = dot > 0 && dot + 1 < name.length ? name.slice(dot + 1).toUpperCase() : mime;
  return t("files.typeSize", { type, size: formatBytes(size) });
}

export function downloadFile(subject: FileSubject) {
  return reportAsync(fileAction(subject, "download"), () => t("files.downloadFailed"));
}

export function DownloadButton(props: { subject: FileSubject; testID: string; corner?: boolean; failure?: FailureSlot }) {
  const save = task(() => downloadFile(props.subject));
  return (
    <If when={props.corner} else={
      <IconButton icon="download" size="small" testID={props.testID} label={t("files.download")} busy={save.busy()} failure={props.failure} onPress={() => void save()} />
    }>
      <MicroButton icon="download" testID={props.testID} label={t("files.download")} busy={save.busy()} failure={props.failure} onPress={() => void save()} />
    </If>
  );
}

function InfoCard(props: { subject: FileSubject; asset: AssetView }) {
  const name = () => fileName(props.subject);
  const save = task(() => downloadFile(props.subject));
  const launch = task(() => reportAsync(fileAction(props.subject, "open")));
  const show = task(() => reportAsync(fileAction(props.subject, "reveal")));
  return (
    <View testID="file-info" class="max-w-full items-center justify-center gap-2 px-4">
      <FileIcon path={name()} size={48} />
      <Txt weight="medium" lines={1} middle>{name()}</Txt>
      <Txt tone="3" size="small" tabular>{typeSize(name(), props.asset.sizeBytes, props.asset.mimeType)}</Txt>
      <View class="mt-2 max-w-full flex-row flex-wrap justify-center gap-2">
        <If when={nativeBrowser}>
          <Button variant="outline" size="small" testID="file-open-default" label={t("files.defaultApp")} busy={launch.busy()} onPress={() => void launch()} />
          <Button variant="outline" size="small" testID="file-reveal" label={desktopText("files.revealInFinder")} busy={show.busy()} onPress={() => void show()} />
        </If>
        <Button icon="download" label={t("files.download")} size="small" testID="file-info-download" busy={save.busy()} onPress={() => void save()} />
      </View>
    </View>
  );
}

const TEXT_LIMIT = 256 * 1024;

const textLines = ["w-3/5", "w-2/5", "w-4/5", "w-1/2", "w-2/3", "w-1/3"];

function TextSkeleton() {
  return (
    <Skeleton class="gap-3 p-4" label={t("files.loading")} testID="file-loading">
      <Each of={textLines} key={(width) => width}>{(width) => <SkeletonBar class={`h-2.5 ${width()}`} fill="soft" />}</Each>
    </Skeleton>
  );
}

function PreviewSkeleton(props: { kind: PreviewKind }) {
  const words = () => props.kind === "text" || props.kind === "mermaid";
  return (
    <If when={words()} else={<Skeleton class="size-16 items-center justify-center" label={t("files.loading")} testID="file-loading"><SkeletonBar class="h-2.5 w-full" fill="soft" /></Skeleton>}>
      <View class="h-full w-full"><TextSkeleton /></View>
    </If>
  );
}

function AssetText(props: { asset: AssetView; subject: FileSubject; mermaid: boolean; source?: boolean }) {
  const text = resource(() => props.asset.url, async (url, { signal }) => {
    if (!props.asset.sizeBytes) return "";
    const reply = await fetch(url, { headers: { Range: `bytes=0-${TEXT_LIMIT - 1}` }, signal });
    if (!reply.ok) throw new Error("File preview unavailable");
    return reply.text();
  });
  const name = () => fileName(props.subject);
  const place = () => JSON.stringify(props.subject);
  const cut = () => props.asset.sizeBytes > TEXT_LIMIT;
  const whole = async () => (cut() ? fileText(props.subject) : { text: text() ?? "" });
  const items = (selected: () => string) => <TextItems selected={selected} whole={whole} testID="file-text" />;
  const plain = () => (
    <If when={!props.source && isMarkdown(name()) && markdownRendered()} else={
      <CodeView path={name()} testID="file-text" line={props.subject.kind === "workspace" ? props.subject.line : undefined} place={place()} text={text() ?? ""} wrap={false} menu={items} />
    }>
      <FileMarkdown text={text() ?? ""} place={place()} envId={props.subject.envId} threadId={props.subject.threadId} path={filePath(props.subject)} />
    </If>
  );
  return (
    <View class="h-full w-full min-h-0">
      <If when={text.error()} else={
        <If when={text() !== undefined} else={<TextSkeleton />}>
          <If when={props.mermaid} else={plain()}>
            <DocumentScroll place={`preview:${place()}`} testID="file-mermaid">
              <MermaidBlock code={text() ?? ""} streaming={false}
                codeView={(value) => <CodeView path={name()} text={value} wrap inline="body" menu={items} />} />
            </DocumentScroll>
          </If>
          <If when={cut()}><PanelNote text={t("files.truncated")} /></If>
        </If>
      }>
        <PanelNote centered text={t("files.readFailed")}><Button variant="outline" size="small" label={t("files.retry")} busy={text.loading()} onPress={text.refetch} /></PanelNote>
      </If>
    </View>
  );
}

function AssetBody(props: { subject: FileSubject; asset: AssetView; area: Area; source?: boolean; binary?: boolean; failed: () => void }) {
  const name = fileName(props.subject);
  const kind = props.source ? "text" : props.asset.kind;
  switch (kind) {
    case "image":
      return <LargeImage src={props.asset.url} name={name} area={props.area} onError={props.failed} />;
    case "video":
      return <VideoPlayer testID="result-video" src={props.asset.url} place={fileKey(props.subject)} paused={false} label={name} onError={props.failed} />;
    case "audio":
      return <AudioPreview url={props.asset.url} name={name} onError={props.failed} />;
    case "pdf":
    case "html":
      return <AssetFrame url={props.asset.url} name={name} html={kind === "html"} onError={props.failed} />;
    case "mermaid":
    case "text":
      if (props.binary) return <InfoCard subject={props.subject} asset={props.asset} />;
      return <AssetText asset={props.asset} subject={props.subject} mermaid={kind === "mermaid"} source={props.source} />;
    case "model":
    case "file":
      return <InfoCard subject={props.subject} asset={props.asset} />;
  }
}

export function CloudOnly(props: { page: string }) {
  return (
    <PanelNote centered testID="file-cloud-only" text={t("files.cloudOnly")}>
      <Button variant="outline" size="small" testID="file-cloud-page" label={t("agent.openCloudPage")} onPress={() => void openUrl(props.page)} />
    </PanelNote>
  );
}

function cloudPage({ kind, envId, threadId }: FileSubject) {
  return kind === "workspace" && threadId ? threadOf(threadId, envId)?.cloudUrl : undefined;
}

export function FilePreview(props: { subject: FileSubject; area?: Area; source?: boolean; binary?: boolean }) {
  const measured = signal<Area>({ width: 0, height: 0 });
  const area = () => props.area ?? measured();
  const asset = assetResource(() => props.subject);
  const failure = signal("");
  const failed = () => asset.value() === null || asset.value()?.url === failure();
  const away = () => asset.offline() && !asset.value();
  const ready = PageReady();
  watch(() => failed() || away() || (asset.value()?.kind ?? "image") !== "image", (settled) => { if (settled) ready(); });
  const retry = () => {
    failure.set("");
    asset.retry();
  };
  const problem = () => {
    if (asset.offline()) return t("files.offline");
    return asset.denied() ? failureText("insufficientScope") : t("files.readFailed");
  };
  return (
    <View testID="file-preview" class="h-full w-full min-h-0 min-w-0 items-center justify-center overflow-hidden pointer-events-box-none"
      onLayout={({ bounds }) => measured.set(bounds.size)}>
      <If when={failed() || away()} else={
        <If when={asset.value()} else={<PreviewSkeleton kind={fileKind(props.subject)} />}>
          {(value) => <Each of={[{ asset: value(), source: props.source, binary: props.binary }]} key={(item) => JSON.stringify([item.asset.url, item.source, item.binary])}>
            {(item) => <AssetBody subject={props.subject} asset={item().asset} area={area()} source={item().source} binary={item().binary}
              failed={() => failure.set(item().asset.url)} />}
          </Each>}
        </If>
      }>
        <If when={asset.offline() || asset.denied() ? undefined : cloudPage(props.subject)} else={
          <PanelNote centered testID="asset-unavailable" text={problem()}>
            <If when={!asset.offline() && !asset.denied()}><Button variant="outline" size="small" label={t("files.retry")} busy={asset.loading()} onPress={retry} /></If>
          </PanelNote>
        }>
          {(page) => <CloudOnly page={page()} />}
        </If>
      </If>
    </View>
  );
}

export function FileContent(props: { subject: FileSubject; source?: boolean }) {
  return (
    <View class="relative min-h-0 flex-1" testID="file-viewer">
      <ResultPane scope={fileKey(props.subject)} copier={copyFeedback}>
        <FilePreview subject={props.subject} source={props.source} />
      </ResultPane>
    </View>
  );
}

export function AssetPanel(props: { subject: FileSubject; source?: boolean }) {
  return (
    <View class="min-h-0 flex-1" testID="files-panel">
      <PanelBar testID="files-bar" lead="text">
        <View class="min-w-0 flex-1"><Txt lines={1} middle>{fileName(props.subject)}</Txt></View>
        <DownloadButton subject={props.subject} testID="file-download" />
        <If when={!props.source && isMarkdown(fileName(props.subject))}><MarkdownToggle /></If>
      </PanelBar>
      <FileContent subject={props.subject} source={props.source} />
    </View>
  );
}

function Thumb(props: { subject: FileSubject }) {
  const image = assetResource(() => fileKind(props.subject) === "image" ? props.subject : null);
  const steady = steadyImage(() => fileKey(props.subject), () => image.value()?.url);
  return (
    <View class="h-full w-full items-center justify-center bg-surface-2">
      <If when={image.value()} else={<FileIcon path={fileName(props.subject)} size={24} />}>
        {(file) => <Image src={file().url} placeholder={steady.placeholder()} onLoad={steady.done} class="h-full w-full object-cover" />}
      </If>
    </View>
  );
}

function page(subject: FileSubject): ReaderPage {
  return {
    key: fileKey(subject), title: fileName(subject),
    render: (area) => <FilePreview subject={subject} area={area()} />,
    thumb: () => <Thumb subject={subject} />,
    download: () => void downloadFile(subject),
  };
}

export function fileGallery(subject: FileSubject, gallery?: FileSubject[]) {
  if (!gallery?.length) return;
  const list = gallery.map(page);
  const start = list.findIndex((item) => item.key === fileKey(subject));
  return start < 0 ? undefined : { start, list };
}

function openHtml(subject: FileSubject) {
  if (!nativeBrowser || !subject.threadId) return openAssetPanel(subject);
  const key = fileKey(subject);
  const existing = workbenchPanes().find((pane) => pane.kind === "browser" && pane.asset && fileKey(pane.asset) === key);
  if (existing?.kind === "browser") return openBrowserPane(existing);
  const pane = browserPane({ envId: subject.envId, threadId: subject.threadId }, "", true);
  pane.location.update((location) => ({ ...location, file: filePath(subject) }));
  openBrowserPane({ ...pane, asset: subject });
}

export function openFile(request: OpenFileRequest) {
  const { subject, host } = request;
  if (showsOwnPage()) return openAssetPanel(subject, false, request.gallery);
  const panel = () => {
    if (subject.kind === "workspace" && subject.envId === currentEnvId() && subject.threadId === currentThreadId()) {
      openFileInWorkbench(subject.path, subject.line);
    } else openAssetPanel(subject);
  };
  const viewer = () => {
    if (!host) return panel();
    host.open({ ...page(subject), trigger: request.trigger, image: true, testID: `${request.testID}-preview`, pages: fileGallery(subject, request.gallery) });
  };
  const open: Record<PreviewKind, () => void> = {
    image: viewer, audio: viewer, video: viewer, pdf: panel, html: () => openHtml(subject),
    mermaid: panel, model: panel, text: panel, file: panel,
  };
  open[fileKind(subject)]();
}

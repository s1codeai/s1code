import { Image, View } from "nsh";
import { t } from "nsh/i18n";
import type { ItemView } from "../../store/client";
import { Icon } from "../../ui/Icon";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
import { openToolInWorkbench } from "../shell/state";
import { CommandOutput, DetailBox } from "../thread/DetailBox";
import { DiffBlock } from "../thread/DiffBlock";

export type ToolKind = "terminal" | "diff" | "search" | "fetch" | "image" | "plan" | "delegation" | "structured";

export function toolKind(item: ItemView): ToolKind {
  switch (item.kind) {
    case "execCommand":
      return "terminal";
    case "editDiff":
      return "diff";
    case "readSearch":
      return "search";
    case "plan":
      return "plan";
    case "delegation":
      return "delegation";
    default:
      if (item.images.length > 0) return "image";
      if (item.action === "fetch") return "fetch";
      return "structured";
  }
}

function isLarge(item: ItemView): boolean {
  switch (toolKind(item)) {
    case "terminal":
      return item.omittedBytes > 0;
    case "diff":
      return item.hunks.reduce((total, hunk) => total + hunk.lines.length, 0) > 40;
    case "search":
      return item.locations.length > 8;
    default:
      return item.preview.length > 600;
  }
}

function WorkbenchLink(props: { itemId: string }) {
  return (
    <Pressable shape="inline" label={t("detail.openInWorkbench")} testID={`open-tool-${props.itemId}`} onPress={() => openToolInWorkbench(props.itemId)}>
      <Txt size="small" tone="3" hoverTone="1">
        {t("detail.openInWorkbench")}
      </Txt>
    </Pressable>
  );
}

function Header(props: { item: ItemView; note?: string; tone?: "2" | "3" | "4" | "destructive" }) {
  return (
    <View class="flex-row items-center gap-2 px-3 pt-2">
      <If when={props.note}>
        {(note) => (
          <Txt size="small" tone={props.tone ?? "3"} lines={1} shrink>
            {note()}
          </Txt>
        )}
      </If>
      <View class="flex-1" />
      <If when={isLarge(props.item)}>
        <WorkbenchLink itemId={props.item.itemId} />
      </If>
    </View>
  );
}

function TerminalView(props: { item: ItemView }) {
  const failed = () => props.item.exitCode != null && props.item.exitCode !== 0;
  return (
    <DetailBox flush follow={props.item.status === "running" ? props.item.outputHead + props.item.outputTail : undefined} testID="tool-terminal">
      <View class="w-full">
        <If when={props.item.exitCode != null}>
          <View class="flex-row items-center gap-2 px-3 pt-2">
            <Icon name={failed() ? "x-circle" : "check-circle"} size={12} tone={failed() ? "destructive" : "success"} />
            <Txt size="small" tone={failed() ? "destructive" : "3"}>
              {t("detail.exitCode", { code: props.item.exitCode ?? 0 })}
            </Txt>
            <View class="flex-1" />
            <If when={isLarge(props.item)}>
              <WorkbenchLink itemId={props.item.itemId} />
            </If>
          </View>
        </If>
        <View class="px-3 pt-2">
          <CommandOutput
            command={props.item.command}
            head={props.item.outputHead}
            tail={props.item.outputTail}
            omitted={props.item.omittedBytes}
          />
        </View>
      </View>
    </DetailBox>
  );
}

function DiffView(props: { item: ItemView }) {
  return (
    <DetailBox flush testID="tool-diff">
      <Header item={props.item} note={props.item.newPath ?? props.item.path} />
      <DiffBlock hunks={props.item.hunks} />
    </DetailBox>
  );
}

function SearchView(props: { item: ItemView }) {
  return (
    <DetailBox testID="tool-search">
      <View class="gap-1">
        <If when={isLarge(props.item)}>
          <View class="flex-row justify-end">
            <WorkbenchLink itemId={props.item.itemId} />
          </View>
        </If>
        <If when={props.item.locations.length > 0} else={<Txt size="code" tone="3">{props.item.preview}</Txt>}>
          <Each of={props.item.locations} key="index">
            {(location) => (
              <Txt size="code" tone="2">
                {location().line != null ? t("detail.location", { path: location().path, line: location().line }) : location().path}
              </Txt>
            )}
          </Each>
        </If>
      </View>
    </DetailBox>
  );
}

function FetchView(props: { item: ItemView }) {
  return (
    <DetailBox testID="tool-fetch">
      <View class="gap-1">
        <View class="flex-row items-center gap-2">
          <Txt size="small" tone="success">
            {t("detail.fetchStatus", { status: 200, type: "text/html" })}
          </Txt>
          <View class="flex-1" />
          <If when={isLarge(props.item)}>
            <WorkbenchLink itemId={props.item.itemId} />
          </If>
        </View>
        <Txt size="small" tone="2">
          {props.item.preview}
        </Txt>
      </View>
    </DetailBox>
  );
}

function PlanView(props: { item: ItemView }) {
  return (
    <DetailBox testID="tool-plan">
      <View class="gap-1">
        <Each of={props.item.entries} key="index">
          {(entry) => (
            <View class="flex-row items-center gap-2">
              <Icon
                name={entry().status === "completed" ? "check-circle" : entry().status === "inProgress" ? "loader" : "dashed-circle"}
                size={14}
                tone={entry().status === "pending" ? "4" : "2"}
              />
              <Txt size="step" tone={entry().status === "inProgress" ? "1" : "3"}>
                {entry().content}
              </Txt>
            </View>
          )}
        </Each>
      </View>
    </DetailBox>
  );
}

function ImageResult(props: { item: ItemView }) {
  return (
    <DetailBox testID="tool-image">
      <View class="gap-2">
        <Each of={props.item.images} key="index">
          {(image) => <Image src={image().src} class="max-h-[240px] w-full rounded-md" style={{ objectFit: "contain" }} />}
        </Each>
        <Txt size="small" tone="4">
          {props.item.images[0]?.mimeType ?? t("detail.image")}
        </Txt>
      </View>
    </DetailBox>
  );
}

function StructuredView(props: { item: ItemView }) {
  return (
    <DetailBox testID="tool-structured">
      <View class="gap-1.5">
        <Header item={props.item} note={props.item.tool} />
        <Txt size="code" tone="2">
          {props.item.preview}
        </Txt>
      </View>
    </DetailBox>
  );
}

function DelegationView(props: { item: ItemView }) {
  return (
    <DetailBox testID="tool-delegation">
      <View class="gap-1">
        <Txt size="small" tone="3">
          {props.item.conclusion ?? props.item.target}
        </Txt>
      </View>
    </DetailBox>
  );
}

export function ToolView(props: { item: ItemView }) {
  switch (toolKind(props.item)) {
    case "terminal":
      return <TerminalView item={props.item} />;
    case "diff":
      return <DiffView item={props.item} />;
    case "search":
      return <SearchView item={props.item} />;
    case "fetch":
      return <FetchView item={props.item} />;
    case "plan":
      return <PlanView item={props.item} />;
    case "image":
      return <ImageResult item={props.item} />;
    case "delegation":
      return <DelegationView item={props.item} />;
    default:
      return <StructuredView item={props.item} />;
  }
}

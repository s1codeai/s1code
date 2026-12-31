import { View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import type { FoundToolView, ItemView, ToolFieldView, ToolPartKind, ToolPartView } from "../../store/types";
import { CodeBlock } from "../../ui/CodeBlock";
import { Markdown } from "../../ui/Markdown";
import { ResultContext } from "../../ui/Result";
import { errorStatus, StatusLine } from "../../ui/Status";
import { Txt } from "../../ui/Txt";
import { CodeText, DetailFrame, ToolResult } from "./ToolDetail";
import { externalWebLink, openLink } from "./open";
import { ThreadScopeContext } from "./scope";
import { foundToolLabel } from "./toolText";
import { WebLink, webLinks } from "./WebLinks";

function Field(props: { field: ToolFieldView }) {
  return (
    <View class="min-w-0 gap-0.5" classList={{ "@[420px]:flex-row @[420px]:gap-3": !props.field.json }}>
      <If when={props.field.name}>
        <View class="min-w-0 shrink-0" classList={{ "@[420px]:w-36": !props.field.json }}>
          <Txt size="code" tone="4" lines={1} middle>{props.field.name}</Txt>
        </View>
      </If>
      <View class="min-w-0" classList={{ "flex-1": !props.field.json }} selectable>
        <If when={props.field.json} else={<CodeText text={props.field.text} />}>
          <CodeBlock code={props.field.text} language="json" />
        </If>
      </View>
    </View>
  );
}

function Fields(props: { fields: ToolFieldView[] }) {
  return (
    <View class="w-full gap-1.5">
      <Each of={props.fields} key="index">{(field) => <Field field={field()} />}</Each>
    </View>
  );
}

function LinkPart(props: { part: ToolPartView }) {
  const scope = ThreadScopeContext();
  const title = () => props.part.title ?? props.part.uri ?? "";
  const url = () => props.part.uri ? externalWebLink(props.part.uri) : undefined;
  const place = () => props.part.uri && props.part.uri !== title() ? props.part.uri : undefined;
  return (
    <View class="min-w-0 items-start gap-0.5" testID="tool-result-link">
      <If when={url() ? scope.selection() : undefined} else={<Txt size="step" tone="2">{title()}</Txt>}>
        {(thread) => <WebLink thread={thread()} url={url() ?? ""} title={title()} />}
      </If>
      <If when={place()}>
        {(uri) => <View class="min-w-0 self-stretch" selectable><Txt size="small" tone="4">{uri()}</Txt></View>}
      </If>
    </View>
  );
}

function MarkdownPart(props: { part: ToolPartView }) {
  const scope = ThreadScopeContext();
  const host = ResultContext();
  return (
    <Markdown testID="tool-result-markdown" size="small" text={props.part.text} hostLinks={webLinks(scope.selection(), "small")}
      onLinkPress={(url, modifiers) => openLink(url, modifiers, scope.thread(), host)} />
  );
}

const partViews: Record<ToolPartKind, (props: { part: ToolPartView }) => JSX.Element> = {
  text: (props) => <View class="w-full" selectable><CodeText text={props.part.text} /></View>,
  markdown: MarkdownPart,
  json: (props) => <CodeBlock code={props.part.text} language="json" />,
  fields: (props) => <Fields fields={props.part.fields} />,
  link: LinkPart,
  error: (props) => <View class="w-full" testID="tool-result-error" selectable><StatusLine multiline status={errorStatus(props.part.text)} /></View>,
};

function Part(props: { part: ToolPartView }) {
  return (
    <Each of={[props.part.kind]} key={(kind) => kind}>
      {(kind) => {
        const Body = partViews[kind()];
        return <Body part={props.part} />;
      }}
    </Each>
  );
}

const fieldLines = (fields: ToolFieldView[]) => fields.map(({ name, text }) => name ? t("detail.field", { name, value: text }) : text).join("\n");

export function ToolInput(props: { fields: ToolFieldView[] }) {
  return (
    <DetailFrame padded testID="tool-input">
      <ToolResult testID="tool-input" title={t("detail.input")} format="text" text={() => fieldLines(props.fields)}>
        {() => <Fields fields={props.fields} />}
      </ToolResult>
    </DetailFrame>
  );
}

export function ToolOutput(props: { value: ItemView }) {
  return (
    <DetailFrame padded testID="tool-output-parts">
      <ToolResult testID="tool-result" title={props.value.tool} format="text" text={() => props.value.preview}>
        {() => (
          <View class="w-full gap-2">
            <Each of={props.value.parts} key="index">{(part) => <Part part={part()} />}</Each>
          </View>
        )}
      </ToolResult>
    </DetailFrame>
  );
}

function FoundTool(props: { tool: FoundToolView }) {
  return (
    <View class="min-w-0 gap-0.5">
      <Txt size="step" tone="2" lines={1} shrink>{foundToolLabel(props.tool)}</Txt>
      <If when={props.tool.description}>{(text) => <Txt size="small" tone="4" lines={2}>{text()}</Txt>}</If>
    </View>
  );
}

export function FoundTools(props: { tools: FoundToolView[] }) {
  const text = () => props.tools.map((tool) => [foundToolLabel(tool), tool.description].filter(Boolean).join("\n")).join("\n\n");
  return (
    <DetailFrame padded testID="found-tools">
      <If when={props.tools.length > 0} else={<Txt size="small" tone="4">{t("step.noTools")}</Txt>}>
        <ToolResult testID="found-tools" title={t("step.searchedTools")} format="text" text={text}>
          {() => (
            <View class="w-full gap-2">
              <Each of={props.tools} key="index">{(tool) => <FoundTool tool={tool()} />}</Each>
            </View>
          )}
        </ToolResult>
      </If>
    </DetailFrame>
  );
}

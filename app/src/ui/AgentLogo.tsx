import { motionEnabled } from "./motion";
import { Image, View, type ImageAsset } from "nsh";
import { t } from "nsh/i18n";
import claude from "../../assets/logos/claude.svg";
import deepseek from "../../assets/logos/deepseek.svg";
import geminiMono from "../../assets/logos/gemini-mono.svg";
import github from "../../assets/logos/github.svg";
import gemini from "../../assets/logos/gemini.png";
import grok from "../../assets/logos/grok.svg";
import openai from "../../assets/logos/openai.svg";
import opencode from "../../assets/logos/opencode.svg";
import piMono from "../../assets/logos/pi-mono.svg";
import pi from "../../assets/logos/pi.svg";
import { Icon } from "./Icon";
import { icons } from "./icons";
import { classes, iconSize, tintTone } from "./styles";
import { breath } from "./Txt";

export type LogoSize = 12 | 14 | 16 | 18;

export type LogoTone = "1" | "2" | "3" | "4" | "on-material" | "destructive";

type Mark = { src: ImageAsset; mono: ImageAsset; tint?: "claude" | "deepseek" | "ink" };

const marks: Record<string, Mark> = {
  claude: { src: claude, mono: claude, tint: "claude" },
  codex: { src: openai, mono: openai, tint: "ink" },
  agy: { src: gemini, mono: geminiMono },
  gemini: { src: gemini, mono: geminiMono },
  grok: { src: grok, mono: grok, tint: "ink" },
  dsh: { src: deepseek, mono: deepseek, tint: "deepseek" },
  pi: { src: pi, mono: piMono },
  opencode: { src: opencode, mono: opencode, tint: "ink" },
};

const brandTints: Record<NonNullable<Mark["tint"]>, string> = {
  claude: "tint-brand-claude",
  deepseek: "tint-brand-deepseek",
  ink: "tint-fg-1",
};

export function hasLogo(kind: string): boolean {
  return kind in marks;
}

export type AgentLogoProps = {
  kind: string;
  size?: LogoSize;
  mono?: LogoTone;
  pulse?: boolean;
  cloud?: boolean;
  testID?: string;
};

export function AgentLogo(props: AgentLogoProps) {
  return (
    <If when={props.cloud} else={<Logo {...props} />}>
      <View class="shrink-0 flex-row items-center gap-0.5">
        <Logo {...props} />
        <CloudMark tone={props.mono} />
      </View>
    </If>
  );
}

export function CloudMark(props: { tone?: LogoTone }) {
  return (
    <View class="shrink-0" role="image" accessibilityLabel={t("agent.cloud")}>
      <Icon name="cloud" size={14} tone={props.tone ?? "3"} />
    </View>
  );
}

function Logo(props: AgentLogoProps) {
  const size = () => props.size ?? 16;
  const fallbackSize = (): 14 | 16 | 18 => {
    const value = size();
    return value === 12 ? 14 : value;
  };
  const mark = () => marks[props.kind];
  const style = () => (props.pulse === true && motionEnabled() ? breath : undefined);
  const tint = (found: Mark) => {
    if (props.mono) return tintTone[props.mono];
    return found.tint && brandTints[found.tint];
  };
  return (
    <If
      when={mark()}
      else={
        <View style={style()}>
          <Icon name="agent" size={fallbackSize()} tone={props.mono ?? "3"} testID={props.testID} />
        </View>
      }
    >
      {(found) => (
        <Image
          testID={props.testID}
          src={props.mono ? found().mono : found().src}
          style={style()}
          class={classes("shrink-0", iconSize[size()], tint(found()))}
        />
      )}
    </If>
  );
}

export function AgentMark(props: { kind: string; size: number; quiet?: boolean }) {
  const frame = () => ({ width: props.size, height: props.size });
  return (
    <If when={marks[props.kind]} else={<Image src={icons.agent} style={frame()} class={classes("shrink-0", props.quiet ? "tint-fg-4" : "tint-fg-1")} />}>
      {(found) => (
        <Image
          src={props.quiet ? found().mono : found().src}
          style={frame()}
          class={classes("shrink-0", props.quiet ? "tint-fg-4" : found().tint && brandTints[found().tint ?? "ink"])}
        />
      )}
    </If>
  );
}

export function GitHubLogo(props: { size?: LogoSize; tone?: LogoTone }) {
  return <Image src={github} class={classes("shrink-0", iconSize[props.size ?? 16], tintTone[props.tone ?? "1"])} />;
}

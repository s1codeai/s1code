import { Image, reduceMotion, View, type ImageAsset } from "nsh";
import claude from "../../assets/logos/claude.svg";
import deepseek from "../../assets/logos/deepseek.svg";
import geminiMono from "../../assets/logos/gemini-mono.svg";
import gemini from "../../assets/logos/gemini.png";
import openai from "../../assets/logos/openai.svg";
import opencode from "../../assets/logos/opencode.svg";
import piMono from "../../assets/logos/pi-mono.svg";
import pi from "../../assets/logos/pi.svg";
import { Icon } from "./Icon";
import { breath } from "./Txt";

export type LogoSize = 12 | 14 | 16 | 18;

export type LogoTone = "1" | "2" | "3" | "4" | "destructive";

type Mark = { src: ImageAsset; mono: ImageAsset; tint?: "claude" | "deepseek" | "ink" };

const marks: Record<string, Mark> = {
  claude: { src: claude, mono: claude, tint: "claude" },
  codex: { src: openai, mono: openai, tint: "ink" },
  agy: { src: gemini, mono: geminiMono },
  gemini: { src: gemini, mono: geminiMono },
  dsh: { src: deepseek, mono: deepseek, tint: "deepseek" },
  pi: { src: pi, mono: piMono },
  opencode: { src: opencode, mono: opencode, tint: "ink" },
};

export function hasLogo(kind: string): boolean {
  return kind in marks;
}

export type AgentLogoProps = {
  kind: string;
  size?: LogoSize;
  mono?: LogoTone;
  pulse?: boolean;
  testID?: string;
};

export function AgentLogo(props: AgentLogoProps) {
  const size = () => props.size ?? 16;
  const iconSize = (): 14 | 16 | 18 => {
    const value = size();
    return value === 12 ? 14 : value;
  };
  const mark = () => marks[props.kind];
  const style = () => (props.pulse === true && !reduceMotion() ? breath : undefined);
  return (
    <If
      when={mark()}
      else={
        <View style={style()}>
          <Icon name="agent" size={iconSize()} tone={props.mono ?? "3"} testID={props.testID} />
        </View>
      }
    >
      {(found) => (
        <Image
          testID={props.testID}
          src={props.mono ? found().mono : found().src}
          style={style()}
          class="shrink-0"
          classList={{
            "size-3": size() === 12,
            "size-3.5": size() === 14,
            "size-4": size() === 16,
            "size-[18px]": size() === 18,
            "tint-brand-claude": !props.mono && found().tint === "claude",
            "tint-brand-deepseek": !props.mono && found().tint === "deepseek",
            "tint-fg-1": props.mono === "1" || (!props.mono && found().tint === "ink"),
            "tint-fg-2": props.mono === "2",
            "tint-fg-3": props.mono === "3",
            "tint-fg-4": props.mono === "4",
            "tint-destructive": props.mono === "destructive",
          }}
        />
      )}
    </If>
  );
}

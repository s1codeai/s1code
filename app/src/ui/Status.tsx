import { signal, View, type JSX } from "nsh";
import { Glyph } from "./Glyph";
import { ProgressRing } from "./motion";
import { ClipText, Tip } from "./Tip";
import { LineMark, Txt } from "./Txt";
import type { Tone } from "./styles";

export type StatusTone = "neutral" | "busy" | "warning" | "error";

export type Status = { tone: StatusTone; text: string; testID?: string; percent?: number | null };

const tones: Record<StatusTone, Tone> = {
  neutral: "3",
  busy: "3",
  warning: "warning",
  error: "destructive",
};

const loud: Record<StatusTone, boolean> = { neutral: false, busy: false, warning: true, error: true };

type StatusOptions = { testID?: string };

export const busyStatus = (text: string, options: StatusOptions = {}): Status => ({ tone: "busy", text, ...options });
export const errorStatus = (text: string | null | undefined, options: StatusOptions = {}): Status | null =>
  text ? { tone: "error", text, ...options } : null;
export const warningStatus = (text: string, options: StatusOptions = {}): Status => ({ tone: "warning", text, ...options });

function fullText(status: Status | null | undefined): JSX.Element | undefined {
  return status && loud[status.tone] ? <Tip label={status.text} placement="top" /> : undefined;
}

export function StatusLine(props: {
  status?: Status | null;
  hint?: string;
  leading?: JSX.Element;
  multiline?: boolean;
  reserve?: boolean;
  testID?: string;
}) {
  const shown = (): Status | null => props.status ?? (props.hint ? { tone: "neutral", text: props.hint } : null);
  const clamped = () => props.multiline !== true;
  const hint = () => clamped() && !props.status ? props.hint : undefined;
  const asked = signal(false);
  const cut = signal(false);
  const tip = () => {
    const text = hint();
    if (text) return <Tip label={text} placement="top" shown={[text]} clipped={cut()} onOpenChange={asked.set} />;
    return clamped() ? fullText(props.status) : undefined;
  };
  return (
    <If when={shown() || props.leading || props.reserve}>
      <View
        testID={props.testID}
        class="min-w-0 flex-row gap-1.5"
        classList={{ "h-[18px] items-center": clamped(), "min-h-[18px] shrink items-start": !clamped() }}
        tooltip={tip()}
      >
        {props.leading}
        <If when={shown()}>
          {(line) => (
            <>
              <If when={line().tone === "busy" && line().percent == null}><LineMark size="small"><Glyph kind="spin" /></LineMark></If>
              <If when={hint()} else={
                <Txt size="small" tone={tones[line().tone]} lines={clamped() ? 1 : undefined} shrink tabular={line().percent != null} testID={line().testID}>
                  {line().text}
                </Txt>
              }>
                {(text) => <ClipText text={text()} size="small" tone="3" probe={asked()} onClip={cut.set} />}
              </If>
              <If when={line().percent != null}>
                <View class="relative h-3.5 w-3.5 shrink-0 self-center" testID="status-progress-ring">
                  <ProgressRing percent={line().percent} thickness={2} />
                </View>
              </If>
            </>
          )}
        </If>
      </View>
    </If>
  );
}

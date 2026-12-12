import { createRoot } from "react-dom/client";
import { useState, useEffect, useTransition } from "react";
import { type Buddy, names, shapes } from "./fiber";
import { FuzzyBuddy } from "./FuzzyBuddy";

const coats = { 短绒: 5.2, 软绒: 8.5, 蓬松: 12 };
const controls = {
  prev: <path d="m14 6-6 6 6 6" />,
  next: <path d="m10 6 6 6-6 6" />,
  pause: <path strokeWidth={2.6} d="M8 6v12M16 6v12" />,
  play: <path fill="currentColor" d="M7 5 19 12 7 19Z" />,
  moon: <path d="M20.5 14.3A9 9 0 0 1 9.7 3.5 8.9 8.9 0 1 0 20.5 14.3Z" />,
  sun: (
    <>
      <circle cx="12" cy="12" r="4" />
      <path d="M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.5 1.5M17.5 17.5 19 19M5 19l1.5-1.5m11-11L19 5" />
    </>
  ),
};
function Action({ icon, title, run }: { icon: keyof typeof controls; title: string; run: () => void }) {
  return (
    <button className="round" aria-label={title} title={title} onClick={run}>
      <svg
        viewBox="0 0 24 24"
        width={17}
        height={17}
        stroke="currentColor"
        fill="none"
        strokeWidth={1.7}
        strokeLinecap="round"
        strokeLinejoin="round"
        aria-hidden
      >
        {controls[icon]}
      </svg>
    </button>
  );
}
function Gallery() {
  const [index, select] = useState(1);
  const [isDark, darken] = useState(matchMedia("(prefers-color-scheme:dark)").matches);
  const [still, pause] = useState(false);
  const [reduced, reduce] = useState(matchMedia("(prefers-reduced-motion:reduce)").matches);
  const [pile, setPile] = useState(8.5);
  const [mode, view] = useState<"compare" | "single">("compare");
  const [pending, start] = useTransition();
  const next = (step: number) => select((i) => (i + names.length + step) % names.length);
  const shape = names[index];
  useEffect(() => {
    const m = matchMedia("(prefers-reduced-motion:reduce)");
    const update = () => reduce(m.matches);
    m.addEventListener("change", update);
    return () => m.removeEventListener("change", update);
  }, []);
  return (
    <main
      className={isDark ? "night" : ""}
      onKeyDown={(e) => {
        if (e.key === "ArrowRight" || e.key === "ArrowLeft") {
          e.preventDefault();
          const step = e.key === "ArrowRight" ? 1 : -1;
          if ((e.target as HTMLElement).closest(".cast")) {
            document
              .querySelectorAll<HTMLButtonElement>(".actor")
              [(index + step + names.length) % names.length]?.focus({ preventScroll: true });
          }
          next(step);
        }
      }}
    >
      <section className="surface cast" aria-label="选择毛绒伙伴">
        {names.map((name, i) => (
          <button
            key={name}
            className="actor"
            aria-label={shapes[name].name}
            title={shapes[name].name}
            aria-pressed={i === index}
            onClick={() => select(i)}
          >
            <FuzzyBuddy shape={name} pile={pile} resolution={440} still={still} className="small" />
          </button>
        ))}
      </section>
      <section className="surface">
        <div className="bar">
          <div className="mode group">
            <button onClick={() => view("compare")} aria-pressed={mode === "compare"}>
              对比阴影
            </button>
            <button onClick={() => view("single")} aria-pressed={mode === "single"}>
              放大看
            </button>
          </div>
          <div className="utilities">
            <Action
              icon={isDark ? "sun" : "moon"}
              title={isDark ? "浅色背景" : "深色背景"}
              run={() => darken(!isDark)}
            />
            {!reduced && (
              <Action
                icon={still ? "play" : "pause"}
                title={still ? "播放动效" : "暂停动效"}
                run={() => pause(!still)}
              />
            )}
          </div>
        </div>
        <div className={"duo " + mode}>
          {mode === "compare" && (
            <figure className="before">
              <FuzzyBuddy
                shape={shape}
                still
                originalShadows
                pile={pile}
                resolution={920}
                className="reference"
              />
              <figcaption>调整前</figcaption>
            </figure>
          )}
          <figure>
            <FuzzyBuddy
              shape={shape}
              still={still || mode === "compare"}
              pile={pile}
              resolution={920}
              className="lead"
            />
            {mode === "compare" && <figcaption>提亮后</figcaption>}
          </figure>
        </div>
        <div className="bar settings">
          <div className="choice">
            <Action icon="prev" title="上一个" run={() => next(-1)} />
            <strong aria-live="polite">{shapes[shape].name}</strong>
            <Action icon="next" title="下一个" run={() => next(1)} />
          </div>
          <div className="group" role="group" aria-label="绒毛长度" aria-busy={pending}>
            {Object.entries(coats).map(([name, length]) => (
              <button key={name} onClick={() => start(() => setPile(length))} aria-pressed={length === pile}>
                {name}
              </button>
            ))}
          </div>
        </div>
      </section>
    </main>
  );
}
function Export() {
  const opts = new URLSearchParams(location.search);
  const key = opts.get("png");
  const length = Number(opts.get("length") || 8.5);
  if (!Object.values(coats).includes(length)) return <Gallery />;
  if (key === "all")
    return (
      <div className="all">
        {names.map((shape) => (
          <FuzzyBuddy key={shape} still pile={length} shape={shape} resolution={1024} />
        ))}
      </div>
    );
  if (!key || !Object.hasOwn(shapes, key)) return <Gallery />;
  return <FuzzyBuddy shape={key as Buddy} still pile={length} resolution={1224} />;
}
createRoot(document.getElementById("root")!).render(
  new URLSearchParams(location.search).has("png") ? <Export /> : <Gallery />,
);

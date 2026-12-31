import { grid, tasks } from "../agents.ts";
import { calm, race, whileVisible } from "../motion.ts";

const all = <T extends Element>(selector: string, root: ParentNode = document) => [
  ...root.querySelectorAll<T>(selector),
];
const one = <T extends Element>(selector: string, root: ParentNode = document) =>
  root.querySelector<T>(selector)!;

const chinese = document.documentElement.lang === "zh-CN";
const pick = (en: string, zh: string) => (chinese ? zh : en);

if (/Windows/.test(navigator.userAgent)) {
  const installer = one<HTMLAnchorElement>("[data-windows]").href;
  for (const button of all<HTMLAnchorElement>("[data-download]")) {
    button.href = installer;
    one("svg", button).remove();
    one("span", button).textContent = pick("Download for Windows", "下载 Windows 预览版");
  }
}

for (const track of all<SVGSVGElement>(".track")) race(track, grid(tasks(pick)));

const typing = (chat: HTMLElement) => {
  const blocks = all<HTMLElement>(":scope > :not(.me)", chat);
  const question = chat.firstElementChild!;
  let turn = 0;
  let timer = 0;
  const show = () => {
    const block = blocks[turn++ % blocks.length]!;
    const copy = block.cloneNode(true) as HTMLElement;
    chat.append(copy);
    while (chat.children.length > 11) question.nextElementSibling!.remove();
    const pieces: [Text, string][] = [];
    if (!block.matches(".gr")) {
      const walker = document.createTreeWalker(copy, NodeFilter.SHOW_TEXT);
      while (walker.nextNode()) {
        const node = walker.currentNode as Text;
        pieces.push([node, node.data]);
        node.data = "";
      }
    }
    write(pieces, 0, 0);
  };
  const write = (pieces: [Text, string][], index: number, shown: number) => {
    const piece = pieces[index];
    if (!piece) {
      timer = window.setTimeout(show, 450);
      return;
    }
    const next = shown + (chinese ? 4 : 11);
    piece[0].data = piece[1].slice(0, next);
    const done = next >= piece[1].length;
    timer = window.setTimeout(() => write(pieces, done ? index + 1 : index, done ? 0 : next), 90);
  };
  return () => {
    timer = window.setTimeout(show, 450);
    return () => clearTimeout(timer);
  };
};

for (const view of all<HTMLElement>(".win")) {
  const chat = view.querySelector<HTMLElement>("[data-stream]");
  const resume = chat && typing(chat);
  whileVisible(view, () => {
    view.classList.add("live");
    const pause = resume?.();
    return () => {
      view.classList.remove("live");
      pause?.();
    };
  });
}

const lane = one<HTMLElement>("[data-dash]");
const capsule = lane.firstElementChild as HTMLElement;
let waiting = 0;
const dash = (delay: number) => {
  clearTimeout(waiting);
  for (const animation of capsule.getAnimations()) animation.cancel();
  waiting = window.setTimeout(() => {
    const end = `translateX(${lane.clientWidth - capsule.offsetWidth - 16}px)`;
    capsule.animate([{ transform: "none" }, { transform: end }], {
      duration: Number(lane.dataset.dash),
      fill: "forwards",
    });
  }, delay);
};
one("[data-again]").addEventListener("click", () => dash(450));

const once = (element: Element, threshold: number, run: () => void) => {
  if (calm.matches) return;
  const observer = new IntersectionObserver(
    ([entry]) => {
      if (!entry!.isIntersecting) return;
      observer.disconnect();
      run();
    },
    { threshold },
  );
  observer.observe(element);
};
once(lane, 0.9, () => dash(600));

const memory = one("[data-memory]");
once(memory, 0.5, () =>
  all<HTMLElement>("i + i", memory).forEach((segment, i) =>
    segment.animate([{ transform: "scaleX(0)" }, { transform: "none" }], {
      duration: 420,
      delay: 150 + i * 90,
      easing: "cubic-bezier(.2,.8,.2,1)",
      fill: "backwards",
    }),
  ),
);

const tabs = all<HTMLButtonElement>("[data-scene]");
for (const tab of tabs) {
  tab.addEventListener("click", () => {
    for (const other of tabs) other.setAttribute("aria-pressed", String(other === tab));
    for (const view of all<HTMLElement>("[data-view]")) {
      view.hidden = view.dataset.view !== tab.dataset.scene;
    }
  });
}

for (const option of all<HTMLButtonElement>(".op")) {
  option.addEventListener("click", () => {
    for (const other of all(".op")) if (other !== option) other.remove();
    one("small", option).textContent = pick("Decided", "已决定");
    option.disabled = true;
  });
}

const copy = one<HTMLButtonElement>("[data-copy]");
copy.addEventListener("click", async () => {
  await navigator.clipboard.writeText(one("[data-command]").textContent!);
  const name = copy.textContent;
  copy.textContent = copy.dataset.copy!;
  copy.disabled = true;
  setTimeout(() => {
    copy.textContent = name;
    copy.disabled = false;
  }, 1600);
});

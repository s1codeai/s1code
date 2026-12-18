export const panelScript = String.raw`(() => {
  if (window.top !== window || window.__s1Panel) return;
  const post = value => window.nsh?.postMessage(JSON.stringify(value));
  let scheduled, lastLocation;
  const changed = () => {
    if (scheduled) return;
    scheduled = true;
    queueMicrotask(() => {
      scheduled = false;
      if (location.href.length > 8192) return;
      const info = {type:"history", url:location.href, title:document.title.slice(0,256),
        back:window.navigation?.canGoBack ?? history.length > 1, forward:window.navigation?.canGoForward};
      const key = JSON.stringify(info);
      if (key !== lastLocation) post(info);
      lastLocation = key;
    });
  };
  if (window.navigation) window.navigation.addEventListener("currententrychange", changed);
  else for (const key of ["pushState", "replaceState"]) {
    const original = history[key];
    history[key] = function(...args) {
      const result = original.apply(this, args);
      changed();
      return result;
    };
  }
  addEventListener("hashchange", changed);
  addEventListener("popstate", changed);
  addEventListener("DOMContentLoaded", () => {
    if (document.head) new MutationObserver(changed).observe(document.head, {childList:true, characterData:true, subtree:true});
  }, {once:true});
  let routes = INITIAL_PORTS;
  const local = url => /^(localhost\.?|127\.0\.0\.1|0\.0\.0\.0|\[::1\]|\[::\])$/i.test(url.hostname);
  const rewrite = input => {
    if (!routes || !local(location)) return input;
    let url;
    try { url = new URL(input, location.href); } catch { return input; }
    if (!local(url) || !/^(https?|wss?):$/.test(url.protocol)) return input;
    const port = url.port || (url.protocol.endsWith("s:") ? "443" : "80");
    const mapped = routes[port];
    if (!mapped || Number(port) === mapped || url.origin === location.origin) return input;
    url.port = String(mapped);
    url.hostname = location.hostname;
    return url.href;
  };
  const logs = [];
  const log = (kind, text) => {
    if (logs.length >= 160) logs.shift();
    logs.push({kind, text: text.slice(0, 768)});
  };
  const logURL = (input, status) => {
    try {
      const url = new URL(input, location.href);
      log("network", (status ? status + " " : "") + url.origin + url.pathname);
    } catch { return; }
  };
  for (const method of ["log","debug","info","warn","error"]) {
    const original = console[method].bind(console);
    console[method] = (...args) => {
      original(...args);
      const text = args.slice(0, 16).map(item => item && typeof item === "object" ? "[object]" : String(item)).join(" ");
      log(method === "warn" ? "warning" : method === "error" ? "error" : "console", text);
    };
  }
  addEventListener("error", e => log("error", String(e.message || "Error")));
  addEventListener("unhandledrejection", e => log("error", String(e.reason)));
  const request = window.fetch;
  window.fetch = function(input, init) {
    const url = input instanceof Request ? input.url : String(input);
    const target = rewrite(url);
    return request.call(this, target === url ? input : input instanceof Request ? new Request(target, input) : target, init)
      .then(response => { logURL(url, response.status); return response; }, error => { logURL(url, "×"); throw error; });
  };
  const open = XMLHttpRequest.prototype.open;
  XMLHttpRequest.prototype.open = function(method, url, ...args) {
    this.addEventListener("loadend", () => logURL(url, this.status), {once: true});
    return open.call(this, method, rewrite(url), ...args);
  };
  if (routes) {
    for (const key of ["WebSocket", "EventSource"]) {
      const Original = window[key];
      if (Original) window[key] = class extends Original {
        constructor(url, ...args) { super(rewrite(url), ...args); }
      };
    }
  }
  if (window.PerformanceObserver) {
    const observer = new PerformanceObserver(records => {
      for (const entry of records.getEntries()) {
        if (!["fetch","xmlhttprequest"].includes(entry.initiatorType)) logURL(entry.name);
      }
    });
    observer.observe({entryTypes: ["resource"]});
  }
  const probe = ({x,y,levels})=>{
    let node = document.elementFromPoint(x,y);
    while (node && node.shadowRoot) {
        const next = node.shadowRoot.elementFromPoint(x,y);
        if (!next || next === node) break;
        node = next;
    }
    if (!node) return null;
    const parent = el => el.parentElement ?? el.getRootNode().host;
    let ancestor = 0;
    while (ancestor < levels && parent(node) && parent(node) !== document.documentElement) {
        node = parent(node);
        ancestor++;
    }
    const rect = node.getBoundingClientRect();
    const style = getComputedStyle(node);
    let fixed = false, left = rect.left, top = rect.top, right = rect.right, bottom = rect.bottom;
    for (let el=node; el; el=parent(el)) {
        const css = getComputedStyle(el);
        if (el !== node && el !== document.body && el !== document.documentElement &&
            (css.overflowX !== "visible" || css.overflowY !== "visible")) {
            const bounds = el.getBoundingClientRect();
            if (css.overflowX !== "visible") {
                left = Math.max(left, bounds.left + el.clientLeft);
                right = Math.min(right, bounds.left + el.clientLeft + el.clientWidth);
            }
            if (css.overflowY !== "visible") {
                top = Math.max(top, bounds.top + el.clientTop);
                bottom = Math.min(bottom, bounds.top + el.clientTop + el.clientHeight);
            }
        }
        if (css.position === "fixed") {fixed=true;break}
    }
    const privateNode = node.matches('input,textarea,select,iframe') || node.isContentEditable;
    const tag = node.localName;
    const name = (node.getAttribute('aria-label') || node.getAttribute('alt') ||
        (privateNode ? '' : node.innerText) || '').trim().replace(/\s+/g,' ').slice(0,120);
    const classes = Array.from(node.classList).slice(0,3).map(c=>'.'+CSS.escape(c)).join('');
    const selector = node.id ? '#'+CSS.escape(node.id) : tag+classes;
    const styles = ['font-size','font-weight','line-height','color','background-color','padding','margin']
        .map(key=>key+': '+style.getPropertyValue(key)).join('; ');
    return {tag:tag.slice(0,48),name,selector:selector.slice(0,160),styles:styles.slice(0,500),
        rect:{x:left,y:top,width:right-left,height:bottom-top},scroll_x:scrollX,scroll_y:scrollY,fixed,ancestor};
};
  let picking = false, bypass = false, origin, cursor, levels = 0;
  let overlay, border, caption, markers, marks = [], hovered, colors;
  const place = (el, r) => Object.assign(el.style, {
    left: r.x + "px", top: r.y + "px", width: r.width + "px", height: r.height + "px"
  });
  const mount = () => {
    if (overlay?.isConnected) return;
    overlay = document.createElement("div");
    overlay.setAttribute("aria-hidden", "true");
    overlay.style.cssText = "all:initial;position:fixed;inset:0;pointer-events:none;z-index:2147483647;user-select:none";
    const root = overlay.attachShadow({mode:"closed"});
    const add = style => {
      const el = document.createElement("div");
      el.style.cssText = style;
      root.append(el);
      return el;
    };
    border = add("position:absolute;display:none;box-sizing:border-box;border:2px solid;pointer-events:none");
    caption = add("position:absolute;display:none;line-height:18px;font:12px system-ui;padding:4px 7px;max-width:80%;overflow:hidden;white-space:nowrap;text-overflow:ellipsis;border-radius:5px;color:white");
    markers = add("position:absolute;inset:0");
    document.documentElement.append(overlay);
  };
  const bound = r => {
    const x = Math.max(0,r.x), y = Math.max(0,r.y);
    const width = Math.min(innerWidth,r.x + r.width) - x, height = Math.min(innerHeight,r.y + r.height) - y;
    return width > 0 && height > 0 ? { x,y,width,height } : null;
  };
  const pick = point => {
    if (!point) return;
    if (origin && Math.abs(point.x-origin.x) >= 4 && Math.abs(point.y-origin.y) >= 4) {
      const rect = bound({x: Math.min(origin.x,point.x), y: Math.min(origin.y,point.y),
        width: Math.abs(point.x-origin.x), height: Math.abs(point.y-origin.y)});
      if (rect) return {rect,tag:"region",name:"",selector:"",styles:"",scroll_x:scrollX,scroll_y:scrollY,fixed:false,ancestor:0};
    }
    const hit = probe({...point, levels});
    if (!hit) return;
    levels = hit.ancestor;
    hit.rect = bound(hit.rect);
    return hit.rect ? hit : undefined;
  };
  const paint = () => {
    if (!overlay) return;
    if (!picking || bypass || !cursor) {
      border.style.display = caption.style.display = "none";
      return;
    }
    const hit = pick(cursor);
    if (!hit) {
      border.style.display = caption.style.display = "none";
      return;
    }
    place(border,hit.rect);
    const color = colors[0];
    Object.assign(border.style, {display:"block",borderColor:color,background:"color-mix(in srgb, " + color + " 10%, transparent)"});
    caption.textContent = hit.tag === "region" ? Math.round(hit.rect.width) + " × " + Math.round(hit.rect.height) :
      hit.tag + (hit.name ? " · " + hit.name : "");
    Object.assign(caption.style,{display:"block", background:color,
      left:Math.max(0, Math.min(innerWidth-caption.offsetWidth, hit.rect.x))+"px",
      top:(hit.rect.y >= 28 ? hit.rect.y-26 : Math.min(innerHeight-26, hit.rect.y+hit.rect.height+3))+"px"});
  };
  const draw = () => {
    if (!markers || !document.documentElement) return;
    markers.replaceChildren();
    for (const mark of marks) {
      const r = mark.rect, shift = mark.fixed ? [0,0] : [mark.sx-scrollX,mark.sy-scrollY];
      const rect = bound({...r,x:r.x+shift[0],y:r.y+shift[1]});
      if (!rect) continue;
      const pin = document.createElement("button");
      pin.type = "button";
      pin.style.cssText = "position:absolute;box-sizing:border-box;border:none;padding:0 5px;min-width:18px;height:18px;font:600 11px/18px system-ui;text-align:center;border-radius:12px;color:white";
      const color = colors[mark.tint % colors.length];
      Object.assign(pin.style,{background:color,left: Math.max(0,Math.min(innerWidth-24,mark.x+shift[0]-8))+"px",
        top:Math.max(0,Math.min(innerHeight-20,mark.y+shift[1]-8))+"px"});
      pin.textContent = mark.label;
      if (!mark.edit && !bypass) {
        Object.assign(pin.style, {pointerEvents:"auto",cursor:"pointer"});
        pin.onclick = e => {
          consume(e);
          post({type:"revise",index:mark.index});
        };
      } else pin.disabled = true;
      markers.append(pin);
      if (mark.edit || mark.index === hovered) {
        const box = document.createElement("div");
        box.style.cssText = "position:absolute;box-sizing:border-box;border:2px solid";
        box.style.borderColor = color;
        place(box,rect);
        markers.prepend(box);
      }
    }
  };
  const consume = e => { e.preventDefault(); e.stopImmediatePropagation(); };
  const point = e => ({x:e.clientX, y:e.clientY});
  const active = () => picking && !bypass;
  const cancel = () => { origin = cursor = undefined; levels = 0; paint(); };
  addEventListener("pointermove", e => {
    if (!active()) return;
    if (!origin && e.target === overlay) return cancel();
    if (!cursor || Math.hypot(e.clientX-cursor.x,e.clientY-cursor.y) > 3) levels = 0;
    cursor = point(e);
    paint();
  },true);
  addEventListener("pointerdown", e => {
    if (!active() || e.button !== 0 || e.target === overlay) return;
    consume(e);
    origin = cursor = point(e);
    paint();
  },true);
  addEventListener("pointerup", e => {
    if (!active() || !origin || e.button !== 0) return;
    consume(e);
    const at = point(e), hit = pick(at);
    cancel();
    if (hit) post({type:"selection", hit, point:at, width:innerWidth, height:innerHeight});
  },true);
  addEventListener("pointercancel",cancel,true);
  addEventListener("pointerout",e => { if (active() && !e.relatedTarget) cancel(); },true);
  addEventListener("click",e => {
    if (e.target === overlay) return;
    if (active()) return consume(e);
    const link = e.composedPath().find(node => node instanceof HTMLAnchorElement && node.href);
    if (link && !link.download && !e.defaultPrevented && ["http:","https:"].includes(link.protocol)) {
      const url = rewrite(link.href);
      if (url !== link.href || link.target === "_blank") { consume(e); location.assign(url); }
    }
  },true);
  addEventListener("keydown",e => {
    if (!picking) return;
    if (e.code === "Space") { consume(e); if (!bypass) { bypass=true; cancel(); draw(); post({type:"bypass",value:true}); } }
    else if (e.key === "Escape") { consume(e); post({type:"escape"}); }
    else if (cursor && ["ArrowUp","ArrowDown"].includes(e.key)) {
      consume(e); levels = Math.max(0, Math.min(64,levels + (e.key === "ArrowUp" ? 1 : -1))); paint();
    }
  },true);
  const resume = () => { if (bypass) { bypass=false; draw(); post({type:"bypass",value:false}); } };
  addEventListener("keyup",e => { if (e.code === "Space" && bypass) { consume(e); resume(); } },true);
  addEventListener("blur",() => { cancel(); resume(); });
  const layout = () => {
    if (!picking && !marks.length) return;
    draw(); paint();
    if (marks.some(mark => mark.edit)) post({type:"scroll",x:scrollX,y:scrollY});
  };
  addEventListener("scroll", layout, true);
  addEventListener("resize", layout);
  window.__s1Panel = {
    update(options) {
      picking = options.picking; colors = options.colors; hovered = options.hovered;
      marks = options.marks; routes = options.routes;
      if (picking || marks.length) mount();
      if (!picking) { cancel(); resume(); }
      if (overlay && !picking && !marks.length) { overlay.remove(); overlay=undefined; }
      draw(); paint();
    },
    capture(hidden) { if (overlay) overlay.style.visibility = hidden ? "hidden" : "visible"; },
    logs() { post({type:"logs", lines:logs.slice(-100)}); },
    style(zoom,appearance) {
      document.documentElement.style.zoom = zoom === 100 ? "" : zoom + "%";
      document.documentElement.style.colorScheme = appearance === "system" ? "" : appearance;
    }
  };
})()`;

export function preload(ports: Record<string, number> | null) {
  return panelScript.replace("INITIAL_PORTS", JSON.stringify(ports));
}

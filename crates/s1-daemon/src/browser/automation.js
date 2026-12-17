(() => {
  const roles = {
    a: "link", button: "button", textarea: "textbox", select: "combobox", option: "option",
    h1: "heading", h2: "heading", h3: "heading", h4: "heading", h5: "heading", h6: "heading",
    img: "img", iframe: "iframe", canvas: "canvas", summary: "button", video: "video",
  };
  const inputRoles = {
    checkbox: "checkbox", radio: "radio", button: "button", submit: "button", reset: "button",
    search: "searchbox", range: "slider", number: "spinbutton", file: "file",
  };
  const compact = text => (text || "").replace(/\s+/g, " ").trim();
  const role = el => el.getAttribute("role")?.split(" ")[0] ||
    (el.localName === "input" ? inputRoles[el.type] || "textbox" : roles[el.localName]) ||
    (el.isContentEditable ? "textbox" : el.hasAttribute("onclick") ? "button" : el.localName);
  const secret = el => el?.matches('input[type="password" i],input[type=file i],[autocomplete*="password" i],[autocomplete*="cc-" i],[autocomplete*="one-time-code" i]');
  const label = el => {
    const by = el.getAttribute("aria-labelledby");
    const ids = by?.split(/\s+/).map(id => el.getRootNode().getElementById(id)?.textContent).join(" ");
    const field = el.matches("input,textarea,select") || el.isContentEditable;
    return compact(ids || el.getAttribute("aria-label") || el.labels?.[0]?.innerText ||
      el.getAttribute("alt") || (role(el) === "button" && el.localName === "input" ? el.value : "") ||
      (!field && el.innerText) || el.getAttribute("placeholder") || el.title).slice(0, 190);
  };
  const visible = el => el.isConnected && el.getClientRects().length > 0 &&
    el.checkVisibility({opacityProperty: true, visibilityProperty: true, contentVisibilityAuto: true});
  const roots = () => {
    const all = [document];
    for (const root of all) {
      for (const el of root.querySelectorAll("*")) {
        if (el.shadowRoot) all.push(el.shadowRoot);
        if (el.localName === "iframe" && el.contentDocument) all.push(el.contentDocument);
        if (all.length >= 64) return all;
      }
    }
    return all;
  };
  const globalRect = el => {
    const box = el.getBoundingClientRect();
    let x = box.x, y = box.y;
    for (let frame = el.ownerDocument.defaultView.frameElement; frame; frame = frame.ownerDocument.defaultView.frameElement) {
      const offset = frame.getBoundingClientRect();
      x += offset.x + frame.clientLeft;
      y += offset.y + frame.clientTop;
    }
    return {x, y, width: box.width, height: box.height};
  };
  const inside = r => r.x < innerWidth && r.x + r.width > 0 && r.y < innerHeight && r.y + r.height > 0;
  const disabled = el => !!el.closest(':disabled,[inert],[aria-disabled="true"]');
  const listed = option => {
    if (option.closest("[hidden]") || getComputedStyle(option).display === "none") return false;
    const group = option.closest("optgroup");
    return !group || getComputedStyle(group).display !== "none";
  };
  const selectable = option => !disabled(option) && listed(option);
  const interactive = 'button,a[href],textarea,select,input:not([type=hidden]),summary,iframe,canvas,video,[onclick],[role],[tabindex],[contenteditable]';
  const readable = 'h1,h2,h3,h4,h5,h6,p,li,td,th,pre,blockquote,figcaption,output,code,img[alt]';
  let refs = new Map(), epoch;
  const snapshot = ({start, fullPage}) => {
    refs = new Map();
    const lines = [];
    let count = 0;
    for (const root of roots()) {
      for (const el of root.querySelectorAll(interactive + "," + readable)) {
        const action = el.matches(interactive);
        if (!action && (el.parentElement?.closest(interactive) || el.querySelector(interactive))) continue;
        if (!visible(el) || (!fullPage && !inside(globalRect(el)))) continue;
        const name = label(el);
        if (!action && !name) continue;
        const kind = role(el);
        const ref = "@" + (start + lines.length);
        const parts = [ref, kind, JSON.stringify(name)];
        if (disabled(el)) parts.push("disabled");
        if (secret(el)) parts.push("private");
        else if (el.matches('input:not([type=checkbox],[type=radio]),textarea,select') && el.value) {
          parts.push("value=" + JSON.stringify(el.value.slice(0, 96)));
        }
        if (el.checked || el.getAttribute("aria-checked") === "true") parts.push("checked");
        if (el.getAttribute("aria-expanded") === "true") parts.push("expanded");
        if (el === root.activeElement) parts.push("focused");
        if (el.localName === "select") {
          const choices = [];
          for (const option of el.options) {
            if (selectable(option)) choices.push(option.label.slice(0, 48));
            if (choices.length === 12) break;
          }
          parts.push("options=" + JSON.stringify(choices));
        }
        const line = parts.join(" ");
        count += line.length + 1;
        if (lines.length >= 128 || count > 12000) return lines.join("\n") + "\n…";
        refs.set(ref, {node: new WeakRef(el), kind, name});
        lines.push(line);
      }
    }
    return lines.join("\n");
  };
  const resolve = locator => {
    if (locator.startsWith("aria-ref=")) locator = locator.slice(9);
    if (locator.startsWith("@")) {
      const ref = refs.get(locator);
      const el = ref?.node.deref();
      if (!el?.isConnected || ref.kind !== role(el) || ref.name !== label(el)) return {error: "stale_ref"};
      return {el};
    }
    const text = locator.startsWith("text=") ? compact(locator.slice(5)) : null;
    const named = /^role=([a-z0-9_-]+)(?:\[name=["'](.*?)["']\])?$/.exec(locator);
    const selector = text != null ? "*" : named ? interactive + "," + readable : locator.replace(/^css=/, "");
    let found;
    for (const root of roots()) {
      let nodes;
      try { nodes = root.querySelectorAll(selector); } catch { return {error: "invalid_locator"}; }
      for (const el of nodes) {
        if (named && (role(el) !== named[1] || (named[2] !== undefined && label(el) !== named[2]))) continue;
        if (text != null && (compact(el.textContent) !== text || [...el.children].some(child => compact(child.textContent) === text))) continue;
        if (!visible(el)) continue;
        if (found) return {error: "ambiguous_locator"};
        found = el;
      }
    }
    return found ? {el: found} : {error: "not_visible"};
  };
  const point = el => {
    if (!visible(el)) return {error: "not_visible"};
    if (disabled(el)) return {error: "disabled"};
    const edge = inside(globalRect(el)) ? "nearest" : "center";
    el.scrollIntoView({block: edge, inline: edge, behavior: "instant"});
    const {x, y, width, height} = globalRect(el);
    const l = Math.max(x, 0), r = Math.min(x + width, innerWidth), t = Math.max(y, 0), b = Math.min(y + height, innerHeight);
    if (r <= l || b <= t) return {error: "not_visible"};
    for (const [a, c] of [[.5, .5], [.2, .5], [.8, .5], [.5, .2], [.5, .8]]) {
      const px = l + a * (r - l), py = t + c * (b - t);
      let root = document, u = px, v = py;
      for (let i = 0; i < 16; i++) {
        const hit = root.elementFromPoint(u, v);
        if (!hit) break;
        if (el === hit || el.contains(hit)) return {point: {x: px, y: py}};
        if (hit.shadowRoot && hit.shadowRoot !== root) root = hit.shadowRoot;
        else if (hit.localName === "iframe" && hit.contentDocument) {
          const offset = hit.getBoundingClientRect();
          u -= offset.x + hit.clientLeft;
          v -= offset.y + hit.clientTop;
          root = hit.contentDocument;
        } else break;
      }
    }
    return {error: "obscured"};
  };
  const focused = () => {
    let el = document.activeElement;
    while (el?.shadowRoot?.activeElement || el?.contentDocument?.activeElement) {
      el = el.shadowRoot?.activeElement || el.contentDocument.activeElement;
    }
    return el;
  };
  const wait = ({locator, text, hidden, timeoutMs}) => new Promise(done => {
    const observer = new MutationObserver(test);
    const seen = new Set();
    const events = ["transitionend", "animationend", "load", "slotchange"];
    const timer = setTimeout(() => finish({error: "wait_timeout"}), timeoutMs);
    function finish(result) {
      clearTimeout(timer);
      observer.disconnect();
      for (const root of seen) for (const evt of events) root.removeEventListener(evt, test, true);
      done(result);
    }
    function test() {
      const result = locator ? resolve(locator) : {el: document.body};
      if (result.error && result.error !== "not_visible") return finish(result);
      const matched = result.el && (!text || compact(result.el.innerText).includes(compact(text)));
      if (hidden ? !matched : matched) return finish({matched: true});
      for (const root of roots()) {
        if (seen.has(root)) continue;
        seen.add(root);
        observer.observe(root, {subtree: true, childList: true, attributes: true, characterData: true});
        for (const evt of events) root.addEventListener(evt, test, true);
      }
    }
    test();
  });
  const choose = (select, option) => {
    select.selectedIndex = option.index;
    select.dispatchEvent(new Event("input", {bubbles: true}));
    select.dispatchEvent(new Event("change", {bubbles: true}));
  };
  let menu;
  const guardSelect = ({x, y}) => {
    menu = undefined;
    let el = document.elementFromPoint(x, y);
    while (el?.shadowRoot) {
      const child = el.shadowRoot.elementFromPoint(x, y);
      if (!child || child === el) break;
      el = child;
    }
    if (el?.localName !== "select" || el.multiple || el.size > 1 || disabled(el) || !el.options.length ||
      el.options.length > 1024 || getComputedStyle(el).appearance === "base-select") return false;
    addEventListener("mousedown", event => {
      if (event.defaultPrevented || !event.isTrusted || !event.composedPath().includes(el)) return;
      event.preventDefault();
      el.focus({preventScroll: true});
      menu = {el, token: crypto.getRandomValues(new Uint32Array(3)).join("-")};
    }, {once: true});
    return true;
  };
  globalThis.s1Preview = args => {
    const {action, locator, text} = args;
    if (action === "copy") {
      const el = focused();
      if (!el || secret(el) || el.localName === "iframe") return "";
      const field = el.matches("textarea,input");
      const value = field && el.selectionStart != null
        ? el.value.slice(el.selectionStart, el.selectionEnd) : el.ownerDocument.getSelection()?.toString();
      if (value && args.cut && value.length <= 262144 && (field || el.isContentEditable)) el.ownerDocument.execCommand("delete");
      return value?.slice(0, 262144) || "";
    }
    if (action === "guardSelect") return guardSelect(args.point);
    if (action === "choices") {
      if (!menu?.el.isConnected || menu.el.options.length > 1024 || disabled(menu.el)) return null;
      menu.entries = [...menu.el.options].filter(listed).map(option => ({
        option, index: option.index, value: option.value, label: option.label,
      }));
      const options = menu.entries.map(({option, label}) => ({
        label: (label || option.value).slice(0, 150), selected: option.selected, disabled: disabled(option),
      }));
      return {token: menu.token, options};
    }
    if (action === "choose") {
      if (menu?.token !== args.token) return false;
      const {el, entries} = menu;
      menu = undefined;
      const entry = entries?.[args.index];
      if (!visible(el) || disabled(el) || !entry) return false;
      const option = el.options[entry.index];
      if (entry.option !== option || !selectable(option) || option.value !== entry.value || option.label !== entry.label) return false;
      choose(el, option);
      return true;
    }
    if (action === "canShowKey") {
      const el = focused();
      return !!el && !secret(el) && el.localName !== "iframe" && el.getRootNode() instanceof Document;
    }
    if (epoch !== args.epoch) {
      refs.clear();
      epoch = args.epoch;
    }
    if (action === "snapshot") return {
      accessibilityTree: snapshot(args), title: document.title.slice(0, 256),
      scroll: {x: scrollX, y: scrollY, height: document.scrollingElement?.scrollHeight},
    };
    if (action === "wait") return wait(args);
    if (action === "scroll" && !locator) {
      window.scrollBy({left: args.dx, top: args.dy, behavior: "instant"});
      return {};
    }
    const result = locator ? resolve(locator) : {el: focused()};
    if (result.error || !result.el) return {error: result.error || "no_focus"};
    const el = result.el;
    if (action === "scroll") {
      el.scrollBy({left: args.dx, top: args.dy, behavior: "instant"});
      return {};
    }
    if (secret(el) && action !== "hover") return {error: "private_field"};
    if (action === "press" && !locator) return {};
    const hit = point(el);
    if (hit.error) return hit;
    if (action === "select") {
      if (el.localName !== "select") return {error: "not_select"};
      const matches = [...el.options].filter(o => (o.value === text || o.label === text) && selectable(o));
      if (!matches.length) return {error: "option_unavailable"};
      if (matches.length !== 1) return {error: "option_not_unique"};
      choose(el, matches[0]);
    }
    if (action === "fill" || action === "type" || action === "press") {
      const editor = el.matches("input,textarea") || el.isContentEditable;
      if (action !== "press" && (!editor || el.readOnly)) return {error: "not_editable"};
      el.focus({preventScroll: true});
      if (focused() !== el || !el.isConnected) return {error: "focus_changed"};
      if (action === "fill") {
        if (el.isContentEditable) el.ownerDocument.getSelection().selectAllChildren(el);
        else el.select();
      }
    }
    return hit;
  };
})()

// Only the lab uses JavaScript. The service has already interpreted the PTY.
const palette = [
  "#181818", "#cd3131", "#0dbc79", "#e5e510", "#2472c8", "#bc3fbc", "#11a8cd", "#dcdcdc",
  "#666666", "#f14c4c", "#23d18b", "#f5f543", "#3b8eea", "#d670d6", "#29b8db", "#fff",
];
function color(value, fallback) {
  if (value == null) return fallback;
  if (Array.isArray(value)) return `rgb(${value.join(",")})`;
  if (value < 16) return palette[value];
  if (value >= 232) {
    const gray = 8 + 10 * (value - 232);
    return `rgb(${gray},${gray},${gray})`;
  }
  const component = n => [0, 95, 135, 175, 215, 255][Math.floor(n) % 6];
  const n = value - 16;
  return `rgb(${component(n / 36)},${component(n / 6)},${component(n)})`;
}
function span(name) {
  const node = document.createElement("span");
  node.className = name;
  return node;
}
function row({runs}) {
  const node = span("row");
  for (const {text, cells, style} of runs) {
    const run = span("run");
    run.textContent = text;
    run.style.width = cells + "ch";
    const fg = color(style.fg, palette[7]), bg = color(style.bg, palette[0]);
    run.style.color = style.inverse ? bg : fg;
    run.style.backgroundColor = style.inverse ? fg : bg;
    if (style.bold) run.style.fontWeight = "bold";
    if (style.dim) run.style.opacity = "0.65";
    if (style.italic) run.style.fontStyle = "italic";
    if (style.underline) run.style.textDecoration = "underline";
    node.append(run);
  }
  return node;
}

const keys = {
  Enter: "\r", Backspace: "\x7f", Tab: "\t", Escape: "\x1b",
  Insert: "\x1b[2~", Delete: "\x1b[3~", PageUp: "\x1b[5~", PageDown: "\x1b[6~",
  F1: "\x1bOP", F2: "\x1bOQ", F3: "\x1bOR", F4: "\x1bOS",
  F5: "\x1b[15~", F6: "\x1b[17~", F7: "\x1b[18~", F8: "\x1b[19~",
  F9: "\x1b[20~", F10: "\x1b[21~", F11: "\x1b[23~", F12: "\x1b[24~",
};
const cursorKeys = {ArrowUp:"A", ArrowDown:"B", ArrowRight:"C", ArrowLeft:"D", Home:"H", End:"F"};
const keypad = {Enter:"M", Add:"k", Subtract:"m", Multiply:"j", Divide:"o", Decimal:"n"};
function key(event, modes) {
  const {key, code, ctrlKey, shiftKey, altKey} = event;
  if (event.metaKey || event.isComposing || (ctrlKey && shiftKey && /^(C|V)$/i.test(key))) return;
  if (modes.application_keypad && code.startsWith("Numpad")) {
    const suffix = code.slice(6);
    if (/^\d$/.test(suffix)) return "\x1bO" + String.fromCharCode(112 + Number(suffix));
    if (keypad[suffix]) return "\x1bO" + keypad[suffix];
  }
  if (cursorKeys[key]) {
    const mod = 1 + Number(shiftKey) + 2 * altKey + 4 * ctrlKey;
    if (mod !== 1) return "\x1b[1;" + mod + cursorKeys[key];
    return (modes.application_cursor ? "\x1bO" : "\x1b[") + cursorKeys[key];
  }
  if (key === "Tab" && shiftKey) return "\x1b[Z";
  if (keys[key]) return keys[key];
  if ([...key].length !== 1) return;
  if (ctrlKey && !event.getModifierState("AltGraph")) {
    if (key === " ") return "\0";
    if (/^[@-_\x61-\x7a]$/.test(key)) return String.fromCharCode(key.charCodeAt(0) & 31);
    return;
  }
  return (altKey && !ctrlKey ? "\x1b" : "") + key;
}

export class Screen {
  node = document.createElement("pre");
  history = span("history");
  grid = span("grid");
  cursor = span("cursor");
  modes = {};
  constructor(input) {
    const node = this.node;
    node.className = "terminal";
    node.tabIndex = 0;
    node.setAttribute("aria-label", "Terminal");
    node.append(this.history, this.grid);
    node.addEventListener("keydown", event => {
      if (!event.isTrusted) return;
      const data = key(event, this.modes);
      if (data) {
        event.preventDefault();
        node.scrollTop = node.scrollHeight;
        input(data);
      }
    });
    node.addEventListener("paste", event => {
      if (!event.isTrusted) return;
      event.preventDefault();
      const text = event.clipboardData.getData("text/plain").replace(/[\x1b\x9b]/g, "");
      if (text) input(this.modes.bracketed_paste ? "\x1b[200~" + text + "\x1b[201~" : text);
    });
    for (const name of ["focus", "blur"]) {
      node.addEventListener(name, event => {
        if (event.isTrusted && this.modes.focus) input(name === "focus" ? "\x1b[I" : "\x1b[O");
      });
    }
    for (const name of ["mousedown", "mouseup", "mousemove", "wheel"]) {
      this.grid.addEventListener(name, event => {
        const {mouse, mouse_encoding: encoding} = this.modes;
        if (!event.isTrusted || event.shiftKey || !mouse || mouse === "off") return;
        const motion = name === "mousemove", up = name === "mouseup";
        if (motion && mouse !== "any_motion" && !(mouse === "button_motion" && event.buttons)) return;
        if (mouse === "press" && name !== "mousedown") return;
        const rect = this.grid.getBoundingClientRect();
        const x = 1 + Math.floor((event.clientX - rect.left) * this.size.cols / rect.width);
        const y = 1 + Math.floor((event.clientY - rect.top) * this.size.rows / rect.height);
        if (x < 1 || y < 1 || x > this.size.cols || y > this.size.rows) return;
        let button = event.button;
        if (motion) button = 32 + (event.buttons & 1 ? 0 : event.buttons & 4 ? 1 : event.buttons & 2 ? 2 : 3);
        if (name === "wheel") button = event.deltaY < 0 ? 64 : 65;
        if (up && encoding !== "sgr") button = 3;
        button += 8 * event.altKey + 16 * event.ctrlKey;
        if (encoding === "default" && Math.max(button, x, y) > 95) return;
        event.preventDefault();
        if (name === "mousedown") node.focus();
        input(encoding === "sgr" ? `\x1b[<${button};${x};${y}${up ? "m" : "M"}`
          : "\x1b[M" + String.fromCharCode(32 + button, 32 + x, 32 + y));
      }, {passive: false});
    }
  }
  focus() {
    this.node.focus();
    this.node.scrollTop = this.node.scrollHeight;
  }
  draw({full, size, cursor, modes, rows, scrollback, scrollback_len}) {
    const {node, grid, history} = this;
    const atBottom = node.scrollTop + node.clientHeight >= node.scrollHeight - 2;
    this.modes = modes;
    this.size = size;
    if (full) {
      node.style.height = size.rows * 1.25 + "em";
      history.replaceChildren();
      grid.style.width = size.cols + "ch";
      grid.replaceChildren(...rows.map(row), this.cursor);
    } else {
      for (const line of rows) grid.children[line.row].replaceWith(row(line));
    }
    history.append(...scrollback.map(row));
    while (history.childElementCount > scrollback_len) history.firstChild.remove();
    this.cursor.hidden = !cursor.visible;
    this.cursor.style.left = cursor.col + "ch";
    this.cursor.style.top = cursor.row * 1.25 + "em";
    if (atBottom || full) node.scrollTop = node.scrollHeight;
  }
}

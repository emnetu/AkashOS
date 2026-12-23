/// What can be pressed and has no room of its own: another thing to press, or a text, lies
/// on the same spot, or something covers it. Everything in the window is looked at, so what
/// is drawn tomorrow is too.
///
/// `above` lies over the rest on purpose and hides what is under it, like the list of the
/// asking field. `whole` stands in view as a whole: nothing that can be pressed in it may
/// reach over the edge of the window.
export function crowded(page, { above = null, whole = null } = {}) {
  return page.evaluate(({ above, whole }) => {
    const kinds = "button, a[href], input, textarea, select, summary, [role=button], [contenteditable=true]";
    /// Less than this is the rounding of a place that is drawn smaller.
    const edge = 1;
    const own = box => ({ left: box.left, top: box.top, right: box.right, bottom: box.bottom });
    const cut = (a, b) => ({
      left: Math.max(a.left, b.left),
      top: Math.max(a.top, b.top),
      right: Math.min(a.right, b.right),
      bottom: Math.min(a.bottom, b.bottom),
    });
    const is = box => box.right - box.left > edge && box.bottom - box.top > edge;
    const clips = new Map();
    /// The part of the window in which something inside of this can be seen.
    const clip = element => {
      if (!element) return { left: 0, top: 0, right: innerWidth, bottom: innerHeight };
      if (!clips.has(element)) {
        const around = clip(element.parentElement);
        const { overflowX, overflowY } = getComputedStyle(element);
        const box = own(element.getBoundingClientRect());
        if (overflowX === "visible") [box.left, box.right] = [around.left, around.right];
        if (overflowY === "visible") [box.top, box.bottom] = [around.top, around.bottom];
        clips.set(element, cut(around, box));
      }
      return clips.get(element);
    };
    const shown = element =>
      !element.closest("[hidden], [inert]") && element.checkVisibility({ opacityProperty: true, visibilityProperty: true, contentVisibilityAuto: true });
    const said = element =>
      `"${(element.getAttribute("aria-label") ?? (element.textContent.trim() || element.className || element.tagName)).replace(/\s+/g, " ").slice(0, 48)}"`;
    const at = box => `at ${[box.left, box.top, box.right, box.bottom].map(Math.round).join(" ")}`;

    const found = new Set();
    const layers = above ? [...document.querySelectorAll(above)].filter(shown) : [];
    for (const layer of layers) {
      const paint = document.createElement("canvas").getContext("2d");
      paint.fillStyle = getComputedStyle(layer).backgroundColor;
      paint.fillRect(0, 0, 1, 1);
      if (paint.getImageData(0, 0, 1, 1).data[3] < 255) found.add(`What is under ${said(layer)} shines through it`);
    }
    const hidden = (element, box) =>
      layers.some(layer => !layer.contains(element) && is(cut(box, own(layer.getBoundingClientRect()))));

    const edges = [own(document.documentElement.getBoundingClientRect()), ...[...document.querySelectorAll(".w-sky")].map(sky => own(sky.getBoundingClientRect()))];
    const pressed = [];
    for (const element of [...document.querySelectorAll(kinds)].filter(shown)) {
      // A line of text that can be pressed may go on in the next row.
      for (const row of element.getClientRects()) {
        const box = cut(own(row), clip(element.parentElement));
        if (!is(box) || hidden(element, box)) continue;
        pressed.push({ element, box });
        const over = edges.some(rim =>
          ["left", "top"].some(side => row[side] < rim[side] - edge && Math.abs(box[side] - rim[side]) < edge) ||
          ["right", "bottom"].some(side => row[side] > rim[side] + edge && Math.abs(box[side] - rim[side]) < edge));
        if (over && whole && element.closest(whole)) found.add(`${said(element)} is cut off by the edge of the window ${at(own(row))}`);
      }
    }

    const texts = [];
    const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    for (let node = walk.nextNode(); node; node = walk.nextNode()) {
      const element = node.parentElement;
      if (!node.data.trim() || !shown(element)) continue;
      const range = document.createRange();
      range.selectNodeContents(node);
      for (const row of range.getClientRects()) {
        // The letters themselves, without the space that a line keeps above and below them.
        const spare = (row.bottom - row.top) / 5;
        const box = cut({ ...own(row), top: row.top + spare, bottom: row.bottom - spare }, clip(element));
        if (is(box) && !hidden(element, box)) texts.push({ element, box, text: node.data.trim().replace(/\s+/g, " ").slice(0, 48) });
      }
    }

    const related = (a, b) => a.contains(b) || b.contains(a);
    for (const [place, one] of pressed.entries()) {
      for (const other of pressed.slice(place + 1)) {
        if (!related(one.element, other.element) && is(cut(one.box, other.box))) {
          found.add(`${said(one.element)} and ${said(other.element)} ${at(cut(one.box, other.box))}`);
        }
      }
      for (const other of texts) {
        if (!related(one.element, other.element) && is(cut(one.box, other.box))) {
          found.add(`${said(one.element)} and the text "${other.text}" ${at(cut(one.box, other.box))}`);
        }
      }
      const { left, top, right, bottom } = one.box;
      const [x, y] = [(left + right) / 2, (top + bottom) / 2];
      const inside = Math.min(4, (right - left) / 4, (bottom - top) / 4);
      for (const [px, py] of [[x, y], [left + inside, y], [right - inside, y], [x, top + inside], [x, bottom - inside]]) {
        const hit = document.elementFromPoint(px, py);
        if (hit && !related(one.element, hit)) {
          found.add(`${said(one.element)} is covered by <${hit.tagName.toLowerCase()} class="${hit.getAttribute("class") ?? ""}"> at ${Math.round(px)} ${Math.round(py)}`);
        }
      }
    }
    return [...found];
  }, { above, whole });
}

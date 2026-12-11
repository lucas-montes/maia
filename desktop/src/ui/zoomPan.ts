/* Zooming into a picture where it stands: the wheel zooms at the pointer, a drag
   moves it, a double-click zooms into that spot, and Fit puts it back. The
   picture keeps its place on the page; nothing opens over it. */

/** How the picture is drawn in its box: scaled from fitting the box's width,
 *  then moved by x, y (px, from the box's top left). */
export interface View {
  scale: number;
  x: number;
  y: number;
}

export const MIN_SCALE = 1;
export const MAX_SCALE = 8;

export const FIT: View = { scale: 1, x: 0, y: 0 };

/** Sizes, in px: the box, and the picture at scale 1 (as wide as the box). */
export interface Sizes {
  boxW: number;
  boxH: number;
  imgW: number;
  imgH: number;
}

/** Keeps the picture over the box: no gap at an edge while it is larger than
 *  the box, and at the top left while it is smaller. */
export function clamp(v: View, s: Sizes): View {
  const w = s.imgW * v.scale;
  const h = s.imgH * v.scale;
  const x = w <= s.boxW ? 0 : Math.min(0, Math.max(s.boxW - w, v.x));
  const y = h <= s.boxH ? 0 : Math.min(0, Math.max(s.boxH - h, v.y));
  return { scale: v.scale, x, y };
}

/** Zooms by `factor` keeping the point (px, py) of the box where it is. */
export function zoomAt(v: View, factor: number, px: number, py: number, s: Sizes): View {
  const scale = Math.min(MAX_SCALE, Math.max(MIN_SCALE, v.scale * factor));
  const k = scale / v.scale;
  return clamp({ scale, x: px - (px - v.x) * k, y: py - (py - v.y) * k }, s);
}

/** Moves the picture by (dx, dy). */
export function panBy(v: View, dx: number, dy: number, s: Sizes): View {
  return clamp({ scale: v.scale, x: v.x + dx, y: v.y + dy }, s);
}

/** Makes `box` a zoomable view of `img`, with −, the scale, + and Fit buttons
 *  in a corner. Returns what lets it go. */
export function mountZoom(box: HTMLElement, img: HTMLImageElement): () => void {
  let view = FIT;
  box.classList.add("ui-zoom");
  img.draggable = false;
  const bar = document.createElement("div");
  bar.className = "ui-zoom-bar";
  bar.innerHTML = `<button type="button" data-zoom="out" aria-label="Zoom out">−</button><span data-zoom-scale>100%</span><button type="button" data-zoom="in" aria-label="Zoom in">+</button><button type="button" data-zoom="fit" title="Fit the width (double-click the picture once zoomed)">Fit</button>`;
  box.append(bar);
  const scaleText = bar.querySelector("[data-zoom-scale]") as HTMLElement;

  const sizes = (): Sizes => ({ boxW: box.clientWidth, boxH: box.clientHeight, imgW: img.offsetWidth, imgH: img.offsetHeight });
  const draw = (): void => {
    img.style.transform = `translate(${view.x}px, ${view.y}px) scale(${view.scale})`;
    scaleText.textContent = `${Math.round(view.scale * 100)}%`;
    box.classList.toggle("is-zoomed", view.scale > 1);
  };
  const point = (e: { clientX: number; clientY: number }): [number, number] => {
    const r = box.getBoundingClientRect();
    return [e.clientX - r.left, e.clientY - r.top];
  };

  const onWheel = (e: WheelEvent): void => {
    e.preventDefault();
    // A trackpad's small steps zoom little; a mouse wheel's notch about 20%.
    const factor = Math.exp(-Math.max(-120, Math.min(120, e.deltaY)) / 600);
    view = zoomAt(view, factor, ...point(e), sizes());
    draw();
  };
  let drag: { x: number; y: number; id: number } | null = null;
  const onDown = (e: PointerEvent): void => {
    if (e.button !== 0 || (e.target as HTMLElement).closest(".ui-zoom-bar")) return;
    drag = { x: e.clientX, y: e.clientY, id: e.pointerId };
    box.setPointerCapture(e.pointerId);
    box.classList.add("is-dragging");
  };
  const onMove = (e: PointerEvent): void => {
    if (!drag || e.pointerId !== drag.id) return;
    view = panBy(view, e.clientX - drag.x, e.clientY - drag.y, sizes());
    drag = { ...drag, x: e.clientX, y: e.clientY };
    draw();
  };
  const onUp = (e: PointerEvent): void => {
    if (!drag || e.pointerId !== drag.id) return;
    drag = null;
    box.classList.remove("is-dragging");
  };
  const onDouble = (e: MouseEvent): void => {
    if ((e.target as HTMLElement).closest(".ui-zoom-bar")) return;
    view = view.scale >= MAX_SCALE / 2 ? FIT : zoomAt(view, 2, ...point(e), sizes());
    draw();
  };
  const onBar = (e: MouseEvent): void => {
    const what = (e.target as HTMLElement).closest<HTMLElement>("[data-zoom]")?.dataset.zoom;
    if (!what) return;
    const s = sizes();
    // The buttons zoom at the middle of what is shown.
    view = what === "fit" ? FIT : zoomAt(view, what === "in" ? 1.5 : 1 / 1.5, s.boxW / 2, s.boxH / 2, s);
    draw();
  };
  // A box that changes size keeps the picture inside it.
  const resized = new ResizeObserver(() => {
    view = clamp(view, sizes());
    draw();
  });

  box.addEventListener("wheel", onWheel, { passive: false });
  box.addEventListener("pointerdown", onDown);
  box.addEventListener("pointermove", onMove);
  box.addEventListener("pointerup", onUp);
  box.addEventListener("pointercancel", onUp);
  box.addEventListener("dblclick", onDouble);
  bar.addEventListener("click", onBar);
  resized.observe(box);
  draw();
  return () => {
    resized.disconnect();
    box.removeEventListener("wheel", onWheel);
    box.removeEventListener("pointerdown", onDown);
    box.removeEventListener("pointermove", onMove);
    box.removeEventListener("pointerup", onUp);
    box.removeEventListener("pointercancel", onUp);
    box.removeEventListener("dblclick", onDouble);
    bar.remove();
  };
}

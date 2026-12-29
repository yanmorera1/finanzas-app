import { useEffect, useLayoutEffect, useRef, useState, type PointerEvent, type ReactNode } from "react";

export interface Tile { name: string; content: ReactNode; /** La gráfica o la imagen aprovecha el alto que sobre. */ fills?: boolean }
type Layout = string[][];

/** Tarjetas en columnas que la persona ordena arrastrando o con las flechas. Cada ancho de ventana recuerda su orden. */
export function Arrange({ tiles, defaults, storage, editing }: {
  tiles: Record<string, Tile>; defaults: Record<number, Layout>; storage: string; editing: boolean;
}) {
  const count = useColumns();
  const [saved, setSaved] = useState<Record<number, Layout>>({});
  const key = `${storage}-${count}`;
  const layout = tidy(saved[count] ?? read(key) ?? defaults[count], defaults[count], Object.keys(tiles));
  const [held, setHeld] = useState<string>();
  const box = useRef<HTMLDivElement>(null);
  const focus = useRef<string>(undefined);
  useSlide(box, JSON.stringify(layout), editing);
  useEffect(() => {
    if (focus.current) box.current?.querySelector<HTMLElement>(`[data-tile="${focus.current}"] .grab`)?.focus();
    focus.current = undefined;
  });

  const current = useRef(layout);
  current.current = layout;
  const place = (id: string, column: number, index: number) => {
    const next = current.current.map((c) => c.filter((x) => x !== id));
    next[column].splice(index, 0, id);
    if (JSON.stringify(next) === JSON.stringify(current.current)) return;
    current.current = next;
    localStorage.setItem(key, JSON.stringify(next));
    setSaved((s) => ({ ...s, [count]: next }));
  };

  const grab = (id: string, e: PointerEvent) => {
    if (e.button) return;
    e.preventDefault();
    setHeld(id);
    const scroller = box.current!.closest(".app")!;
    const move = (e: globalThis.PointerEvent) => {
      const view = scroller.getBoundingClientRect();
      if (e.clientY > view.bottom - 40) scroller.scrollBy(0, 14);
      if (e.clientY < view.top + 90) scroller.scrollBy(0, -14);
      const columns = [...box.current!.children];
      const column = columns.findIndex((c) => e.clientX <= c.getBoundingClientRect().right);
      const target = columns[column] ?? columns.at(-1)!;
      // Solo cuentan las demás tarjetas: así la que se arrastra no se persigue a sí misma.
      const others = [...target.children].filter((c) => (c as HTMLElement).dataset.tile !== id);
      const index = others.filter((c) => {
        const r = c.getBoundingClientRect();
        return r.top + r.height / 2 < e.clientY;
      }).length;
      place(id, columns.indexOf(target), index);
    };
    const stop = () => {
      setHeld(undefined);
      removeEventListener("pointermove", move);
      removeEventListener("pointerup", stop);
      removeEventListener("pointercancel", stop);
    };
    addEventListener("pointermove", move);
    addEventListener("pointerup", stop);
    addEventListener("pointercancel", stop);
  };

  const nudge = (id: string, arrow: string): boolean => {
    const column = layout.findIndex((c) => c.includes(id));
    const index = layout[column].indexOf(id);
    const [dx, dy] = { ArrowUp: [0, -1], ArrowDown: [0, 1], ArrowLeft: [-1, 0], ArrowRight: [1, 0] }[arrow] ?? [0, 0];
    if (!dx && !dy) return false;
    if (layout[column + dx] && index + dy >= 0) {
      focus.current = id;
      place(id, column + dx, Math.min(index + dy, layout[column + dx].length));
    }
    return true;
  };

  return (
    <div className={`board arrange${editing ? " editing" : ""}`} ref={box} style={{ gridTemplateColumns: `repeat(${count}, minmax(0, 1fr))` }}>
      {layout.map((column, n) => (
        <div className="col" key={n}>
          {column.map((id) => (
            <div key={id} data-tile={id} className={`tile${tiles[id].fills ? " fills" : ""}${held === id ? " held" : ""}`}>
              <div inert={editing}>{tiles[id].content}</div>
              {editing && (
                <button className="grab" aria-label={`Mover ${tiles[id].name}. Usa las flechas del teclado`} onPointerDown={(e) => grab(id, e)}
                  onKeyDown={(e) => nudge(id, e.key) && e.preventDefault()}>
                  <span className="glass">{tiles[id].name}</span>
                </button>
              )}
            </div>
          ))}
        </div>
      ))}
    </div>
  );
}

export function resetArrange(storage: string) {
  for (const n of [1, 2, 3]) localStorage.removeItem(`${storage}-${n}`);
}

function read(key: string): Layout | null {
  try {
    return JSON.parse(localStorage.getItem(key) ?? "null");
  } catch {
    return null;
  }
}

/** Quita lo que ya no existe y agrega lo nuevo donde iría por defecto. */
export function tidy(layout: Layout, fallback: Layout, ids: string[]): Layout {
  const seen = new Set<string>();
  const out = fallback.map((_, n) => (Array.isArray(layout[n]) ? layout[n] : []).filter((id) => ids.includes(id) && !seen.has(id) && seen.add(id)));
  fallback.forEach((column, n) => column.forEach((id) => {
    if (ids.includes(id) && !seen.has(id)) out[n].push(id);
  }));
  return out;
}

function useColumns(): number {
  const get = () => (matchMedia("(min-width: 1560px)").matches ? 3 : matchMedia("(min-width: 1020px)").matches ? 2 : 1);
  const [count, setCount] = useState(get);
  useEffect(() => {
    const update = () => setCount(get());
    addEventListener("resize", update);
    return () => removeEventListener("resize", update);
  }, []);
  return count;
}

/** Al reordenar, cada tarjeta se desliza desde donde estaba. */
function useSlide(box: { current: HTMLDivElement | null }, order: string, editing: boolean) {
  const before = useRef(new Map<string, DOMRect>());
  useLayoutEffect(() => {
    const origin = box.current!.getBoundingClientRect();
    const calm = matchMedia("(prefers-reduced-motion: reduce)").matches;
    const now = new Map<string, DOMRect>();
    for (const el of box.current!.querySelectorAll<HTMLElement>("[data-tile]")) {
      el.getAnimations().forEach((a) => a.cancel());
      const r = el.getBoundingClientRect();
      const at = new DOMRect(r.x - origin.x, r.y - origin.y, r.width, r.height);
      const old = before.current.get(el.dataset.tile!);
      now.set(el.dataset.tile!, at);
      if (editing && !calm && old && (old.x !== at.x || old.y !== at.y)) {
        el.animate([{ transform: `translate(${old.x - at.x}px, ${old.y - at.y}px)` }, { transform: "none" }], { duration: 240, easing: "cubic-bezier(0.2, 0.9, 0.3, 1)" });
      }
    }
    before.current = now;
  }, [box, order, editing]);
}

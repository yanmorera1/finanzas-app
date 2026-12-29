import { useEffect, useRef, useState, type ReactNode } from "react";
import { shortMoney } from "../lib/format";

function useSize() {
  const ref = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState([0, 0]);
  useEffect(() => {
    const watch = new ResizeObserver(([e]) => setSize([Math.round(e.contentRect.width), Math.round(e.contentRect.height)]));
    watch.observe(ref.current!);
    return () => watch.disconnect();
  }, []);
  return [ref, ...size] as const;
}

/** Marcas redondas que cubren el máximo: 0, 500 mil, 1 M… */
function ticks(max: number, count = 3): number[] {
  if (max <= 0) return [0];
  const rough = max / count;
  const power = 10 ** Math.floor(Math.log10(rough));
  const step = [1, 2, 2.5, 5, 10].map((n) => n * power).find((s) => s >= rough)!;
  return Array.from({ length: Math.ceil(max / step) + 1 }, (_, n) => n * step);
}

export interface Series {
  name: string;
  /** Color de la serie, como `var(--chart-1)`. */
  color: string;
  points: { x: number; y: number }[];
  dashed?: boolean;
  /** El valor se mantiene hasta el siguiente punto. */
  step?: boolean;
  /** Hasta dónde se extiende el último valor de una serie `step`. */
  until?: number;
  area?: boolean;
}

const at = (s: Series, x: number): number | undefined => {
  if (s.until !== undefined && x > s.until) return undefined;
  const next = s.points.findIndex((p) => p.x >= x);
  if (next === -1) return s.step ? s.points.at(-1)?.y : undefined;
  const [a, b] = [s.points[next - 1], s.points[next]];
  if (b.x === x) return s.points.filter((p) => p.x === x).at(-1)!.y;
  if (!a) return undefined;
  return s.step ? a.y : a.y + ((b.y - a.y) * (x - a.x)) / (b.x - a.x);
};

const TOP = 14, BOTTOM = 24, RIGHT = 14;

/** Líneas en un solo eje, con cursor que lee todas las series a la vez. */
export function LineChart({ series, domain, xTicks, xLabel, tipLabel, height: least = 200, label, mark, max }: {
  series: Series[]; domain: [number, number]; xTicks: number[]; xLabel: (x: number) => string; tipLabel?: (x: number) => string;
  /** Alto mínimo: si la tarjeta es más alta, la gráfica la llena. */
  height?: number; label: string; mark?: { x: number; text: string }; max?: number;
}) {
  const [ref, width, height] = useSize();
  const [hover, setHover] = useState<number>();
  const top = max ?? Math.max(1, ...series.flatMap((s) => s.points.map((p) => p.y)));
  const bottom = Math.min(0, ...series.flatMap((s) => s.points.map((p) => p.y)));
  const grid = [...ticks(-bottom).slice(1).map((t) => -t).reverse(), ...ticks(top)];
  const left = Math.max(...grid.map((t) => shortMoney(t).length)) * 7 + 10;
  const [w, h] = [width - left - RIGHT, height - TOP - BOTTOM];
  const X = (x: number) => left + ((x - domain[0]) / (domain[1] - domain[0] || 1)) * w;
  const Y = (y: number) => TOP + h - ((y - grid[0]) / (grid.at(-1)! - grid[0])) * h;
  const path = (s: Series) => s.points.map((p, n) => {
    if (!n) return `M${X(p.x)},${Y(p.y)}`;
    return s.step ? `H${X(p.x)}V${Y(p.y)}` : `L${X(p.x)},${Y(p.y)}`;
  }).join("") + (s.step && s.points.length ? `H${X(s.until ?? domain[1])}` : "");
  const move = (clientX: number, box: DOMRect) => {
    const x = domain[0] + ((clientX - box.left - left) / w) * (domain[1] - domain[0]);
    setHover(Math.round(Math.min(domain[1], Math.max(domain[0], x))));
  };
  return (
    <div className="chart fill" ref={ref} style={{ minHeight: least }}>
      {w > 0 && (
        <svg width={width} height={height} role="img" aria-label={label} tabIndex={0}
          onPointerMove={(e) => move(e.clientX, e.currentTarget.getBoundingClientRect())} onPointerLeave={() => setHover(undefined)}
          onBlur={() => setHover(undefined)}
          onKeyDown={(e) => {
            const by = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
            if (by) setHover((x) => Math.min(domain[1], Math.max(domain[0], (x ?? domain[0]) + by)));
          }}>
          {grid.map((t) => (
            <g key={t}><line className="grid" x1={left} x2={width - RIGHT} y1={Y(t)} y2={Y(t)} />
              <text x={left - 8} y={Y(t) + 4} textAnchor="end">{shortMoney(t)}</text></g>
          ))}
          {xTicks.map((t) => (
            <text key={t} x={X(t)} y={height - 5} textAnchor={X(t) > width - 34 ? "end" : X(t) < left + 12 ? "start" : "middle"}>{xLabel(t)}</text>
          ))}
          {mark && (
            <g className="mark"><line x1={X(mark.x)} x2={X(mark.x)} y1={TOP} y2={TOP + h} />
              <text x={X(mark.x) + (X(mark.x) > width / 2 ? -6 : 6)} y={TOP + 9} textAnchor={X(mark.x) > width / 2 ? "end" : "start"}>{mark.text}</text></g>
          )}
          {series.map((s) => s.area && s.points.length > 1 && (
            <path key={`${s.name}-a`} d={`${path(s)}V${Y(0)}H${X(s.points[0].x)}Z`} fill={s.color} opacity="0.12" />
          ))}
          {series.map((s) => (
            <path key={s.name} d={path(s)} fill="none" stroke={s.color} strokeWidth="2" strokeLinejoin="round" strokeLinecap="round"
              strokeDasharray={s.dashed ? "2 5" : undefined} />
          ))}
          {hover !== undefined && (
            <g>
              <line className="cursor" x1={X(hover)} x2={X(hover)} y1={TOP} y2={TOP + h} />
              {series.map((s) => {
                const y = at(s, hover);
                return y !== undefined && <circle key={s.name} className="dot" cx={X(hover)} cy={Y(y)} r="4.5" fill={s.color} />;
              })}
            </g>
          )}
        </svg>
      )}
      {hover !== undefined && (
        <Tip x={X(hover)} width={width} title={(tipLabel ?? xLabel)(hover)}
          rows={series.map((s) => ({ name: s.name, color: s.color, value: at(s, hover) }))} />
      )}
    </div>
  );
}

function Tip({ x, width, title, rows }: { x: number; width: number; title: string; rows: { name: string; color?: string; value?: number }[] }) {
  return (
    <div className="tip" style={x > width / 2 ? { right: width - x + 12 } : { left: x + 12 }}>
      <b>{title}</b>
      {rows.map((r) => r.value !== undefined && (
        <span key={r.name}>{r.color && <i style={{ background: r.color }} />}{r.name}<em>{shortMoney(r.value)}</em></span>
      ))}
    </div>
  );
}

export interface Column { key: string; label: string; tip: string; value: number; compare?: number; color?: string; faded?: boolean }

/** Columnas de una serie, o dos lado a lado con `compare`. */
export function Columns({ columns, names, height: least = 180, fill, label, every = 1, picked, onPick }: {
  columns: Column[]; names: [string, string?]; height?: number; label: string; every?: number;
  /** Llena el alto que sobre en la tarjeta. */
  fill?: boolean; picked?: string; onPick?: (key: string) => void;
}) {
  const [ref, width, measured] = useSize();
  const height = fill ? measured : least;
  const [hover, setHover] = useState<number>();
  const grid = ticks(Math.max(1, ...columns.flatMap((c) => [c.value, c.compare ?? 0])), 2);
  const left = Math.max(...grid.map((t) => shortMoney(t).length)) * 7 + 10;
  const [w, h] = [width - left - 4, height - TOP - BOTTOM];
  const slot = w / columns.length;
  const pair = columns.some((c) => c.compare !== undefined);
  const bar = Math.min(pair ? 18 : 30, (slot - 2) / (pair ? 2 : 1) - 1);
  const Y = (y: number) => TOP + h - (Math.max(0, y) / grid.at(-1)!) * h;
  const rect = (x: number, y: number) => {
    const top = Y(y), r = Math.min(4, bar / 2, TOP + h - top);
    return `M${x},${TOP + h}V${top + r}q0,${-r} ${r},${-r}h${bar - 2 * r}q${r},0 ${r},${r}V${TOP + h}Z`;
  };
  const c = hover === undefined ? undefined : columns[hover];
  const dim = (key: string, n: number) => (hover !== undefined ? hover !== n : picked !== undefined && picked !== key);
  return (
    <div className={`chart${fill ? " fill" : ""}`} ref={ref} style={fill ? { minHeight: least } : { height: least }}>
      {w > 0 && (
        <svg width={width} height={height} role="img" aria-label={label} onPointerLeave={() => setHover(undefined)}>
          {grid.map((t) => (
            <g key={t}><line className="grid" x1={left} x2={width - 4} y1={Y(t)} y2={Y(t)} />
              <text x={left - 8} y={Y(t) + 4} textAnchor="end">{shortMoney(t)}</text></g>
          ))}
          {columns.map((c, n) => {
            const mid = left + slot * (n + 0.5);
            return (
              <g key={c.key}>
                <g opacity={c.faded || dim(c.key, n) ? 0.45 : 1}>
                {c.value > 0 && <path d={rect(pair ? mid - bar - 1 : mid - bar / 2, c.value)} fill={c.color ?? "var(--chart-1)"} />}
                {(c.compare ?? 0) > 0 && <path d={rect(mid + 1, c.compare!)} fill="var(--chart-2)" />}
                </g>
                {n % every === 0 && <text x={mid} y={height - 5} textAnchor="middle">{c.label}</text>}
                <rect x={left + slot * n} y={0} width={slot} height={height} fill="transparent" onPointerEnter={() => setHover(n)}
                  onClick={onPick && (() => onPick(c.key))} />
              </g>
            );
          })}
        </svg>
      )}
      {c && (
        <Tip x={left + slot * (hover! + 0.5)} width={width} title={c.tip} rows={[
          { name: names[0], color: pair ? c.color ?? "var(--chart-1)" : undefined, value: c.value },
          ...(names[1] && c.compare !== undefined ? [{ name: names[1], color: "var(--chart-2)", value: c.compare }] : []),
        ]} />
      )}
    </div>
  );
}

export interface BarRow { key: string; name: string; value: number; start?: number; tone?: "good" | "plain" | "soft"; text?: string }

/** Barras horizontales con el valor escrito. `start` las corre para formar una cascada. */
export function Bars({ rows, max, onPick }: { rows: BarRow[]; max?: number; onPick?: (key: string) => void }) {
  const top = max ?? Math.max(1, ...rows.map((r) => (r.start ?? 0) + r.value));
  return (
    <ul className="bars">
      {rows.map((r) => {
        const content = (
          <>
            <span>{r.name}</span>
            <span className="track" aria-hidden="true">
              <i className={r.tone ?? "plain"} style={{ left: `${((r.start ?? 0) / top) * 100}%`, width: `${(r.value / top) * 100}%` }} />
            </span>
            <span className="num">{r.text ?? shortMoney(r.value)}</span>
          </>
        );
        return <li key={r.key}>{onPick ? <button onClick={() => onPick(r.key)}>{content}</button> : <div>{content}</div>}</li>;
      })}
    </ul>
  );
}

export function Legend({ items }: { items: { name: string; color: string; dashed?: boolean }[] }) {
  return (
    <p className="chart-legend">
      {items.map((i) => <span key={i.name}><i className={i.dashed ? "dashed" : ""} style={{ color: i.color }} />{i.name}</span>)}
    </p>
  );
}

/** Tarjeta de vidrio con título. La conclusión va en palabras y la gráfica la sustenta. */
export function Card({ title, note, action, children, className = "" }: {
  title?: ReactNode; note?: ReactNode; action?: ReactNode; children: ReactNode; className?: string;
}) {
  return (
    <section className={`card ${className}`}>
      {title && (
        <div className="section-head"><h2>{title}</h2>{action}</div>
      )}
      {note && <p className="note">{note}</p>}
      {children}
    </section>
  );
}

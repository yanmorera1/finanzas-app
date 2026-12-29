import { createContext, useContext, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { money } from "../lib/format";

/** Partes del campo azul que cada pantalla llena: vistas a la izquierda, controles a la derecha y la cabecera debajo. */
export interface SeaSlots { views: HTMLElement | null; controls: HTMLElement | null; hero: HTMLElement | null }
export const SeaContext = createContext<SeaSlots>({ views: null, controls: null, hero: null });

/** Controles de la pantalla, junto a sus vistas. */
export function Header({ children }: { children: ReactNode }) {
  const { controls } = useContext(SeaContext);
  return controls && createPortal(children, controls);
}

/** Pestañas dentro de una sección: las vistas de Mes, cada deuda o cada proyecto. */
export function Views<T extends string | number>({ label, items, value, onChange }: {
  label: string; items: readonly (readonly [T, string])[]; value: T; onChange: (v: T) => void;
}) {
  const { views } = useContext(SeaContext);
  return views && createPortal(
    <nav className="glass tabs" aria-label={label}>
      {items.map(([key, name]) => <button key={key} aria-current={key === value ? "page" : undefined} onClick={() => onChange(key)}>{name}</button>)}
    </nav>, views);
}

/** La cabecera: qué se mira, su cifra y la gráfica que la explica. */
export function Sea({ title, value, side, note, children }: {
  title: string; value?: ReactNode; side?: ReactNode; note?: ReactNode; children?: ReactNode;
}) {
  const { hero } = useContext(SeaContext);
  return hero && createPortal(
    <>
      <div className="headline">
        <div><h1>{title}</h1>{value !== undefined && <strong className="figure">{value}</strong>}{note && <p>{note}</p>}</div>
        {side}
      </div>
      {children}
    </>, hero);
}

export interface Part { key: string; name: string; value: number; tone: "sun" | "bar" | "deep" | "due" }

/** Franja de lado a lado: cada parte ocupa lo que pesa en el total. */
export function Band({ parts, label }: { parts: Part[]; label: string }) {
  const shown = parts.filter((p) => p.value > 0);
  const total = shown.reduce((sum, p) => sum + p.value, 0);
  if (!total) return null;
  return (
    <dl className="band" aria-label={label}>
      {shown.map((p) => {
        const share = (p.value / total) * 100;
        return (
          <div key={p.key} className={`tone-${p.tone}`} style={{ width: `${share}%` }} title={`${p.name}: ${money(p.value)}`}>
            <dt><span>{p.name}</span><span>{share.toLocaleString("es-CO", { maximumFractionDigits: 1 })} %</span></dt>
            <dd>{money(p.value)}</dd>
          </div>
        );
      })}
    </dl>
  );
}

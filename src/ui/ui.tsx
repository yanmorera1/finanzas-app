import { useEffect, useId, useRef, useState, type FormEvent, type ReactNode } from "react";
import type { Account, Category } from "../lib/api";
import { addMonths, monthName, typedMoney } from "../lib/format";
import { Icon } from "./Icon";

export function Field({ label, children, hint }: { label: string; children: ReactNode; hint?: ReactNode }) {
  return (
    <label className="field">
      <span>{label}</span>
      {children}
      {hint && <small>{hint}</small>}
    </label>
  );
}

export function MoneyInput({ value, onChange, autoFocus, label, placeholder = "0" }: {
  value: string; onChange: (text: string) => void; autoFocus?: boolean; label?: string; placeholder?: string;
}) {
  return (
    <span className="money-input">
      <span aria-hidden="true">$</span>
      <input inputMode="decimal" value={value} aria-label={label} autoFocus={autoFocus} placeholder={placeholder}
        onChange={(e) => onChange(typedMoney(e.target.value))} />
    </span>
  );
}

export function Dialog({ title, onClose, children }: { title: string; onClose: () => void; children: ReactNode }) {
  const ref = useRef<HTMLDialogElement>(null);
  const id = useId();
  useEffect(() => {
    const d = ref.current!;
    if (!d.open) d.showModal();
  }, []);
  return (
    <dialog ref={ref} aria-labelledby={id} onCancel={(e) => { e.preventDefault(); onClose(); }}
      onMouseDown={(e) => e.target === ref.current && onClose()}>
      <div className="dialog-body">
        <h2 id={id}>{title}</h2>
        {children}
      </div>
    </dialog>
  );
}

/** Formulario que muestra el error del núcleo y evita el doble envío. */
export function Form({ submit, children, action, onCancel, extra }: {
  submit: () => Promise<unknown>; children: ReactNode; action: string; onCancel?: () => void; extra?: ReactNode;
}) {
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const send = async (e: FormEvent) => {
    e.preventDefault();
    if (busy) return;
    setBusy(true);
    setError(undefined);
    try {
      await submit();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <form onSubmit={send} noValidate>
      {children}
      {error && <p className="error" role="alert">{error}</p>}
      <div className="actions">
        {extra}
        <span className="spacer" />
        {onCancel && <button type="button" onClick={onCancel}>Cancelar</button>}
        <button className="primary" disabled={busy}><Icon name={action === "Eliminar" ? "trash" : action === "Dividir" ? "split" : "check"} />{action}</button>
      </div>
    </form>
  );
}

export function MonthPicker({ month, onChange, min }: { month: string; onChange: (m: string) => void; min?: string }) {
  return (
    <div className="month-picker">
      <button aria-label="Mes anterior" disabled={min !== undefined && month <= min} onClick={() => onChange(addMonths(month, -1))}>‹</button>
      <span aria-live="polite">{monthName(month)}</span>
      <button aria-label="Mes siguiente" onClick={() => onChange(addMonths(month, 1))}>›</button>
    </div>
  );
}

export function CategorySelect({ categories, value, onChange, income = false, empty = "Sin categoría", label, topOnly = false }: {
  categories: Category[]; value: number | null; onChange: (id: number | null) => void; income?: boolean;
  empty?: string; label?: string; topOnly?: boolean;
}) {
  const visible = categories.filter((c) => (c.kind === "income") === income);
  return (
    <select aria-label={label} value={value ?? ""} onChange={(e) => onChange(e.target.value ? Number(e.target.value) : null)}>
      <option value="">{empty}</option>
      {visible.filter((c) => c.parent_id === null).flatMap((c) => [
        <option key={c.id} value={c.id}>{c.name}</option>,
        ...(topOnly ? [] : visible.filter((s) => s.parent_id === c.id).map((s) => (
          <option key={s.id} value={s.id}>{`\u2003${s.name}`}</option>
        ))),
      ])}
    </select>
  );
}

export function AccountSelect({ accounts, value, onChange, empty }: {
  accounts: Account[]; value: number | null; onChange: (id: number) => void; empty?: string;
}) {
  return (
    <select value={value ?? ""} onChange={(e) => onChange(Number(e.target.value))}>
      {empty && <option value="" disabled>{empty}</option>}
      {accounts.map((a) => <option key={a.id} value={a.id}>{a.name}</option>)}
    </select>
  );
}

/** Barra de avance. Al acercarse al límite cambia de color, salvo si llenarla es lo esperado (`full`). */
export function Meter({ value, max, label, full = false }: {
  value: number; max: number; label: string; full?: boolean;
}) {
  const ratio = max > 0 ? Math.max(0, value) / max : value > 0 ? 1 : 0;
  return (
    <div className={`meter${ratio > 1 ? " over" : ratio >= 0.8 && !full ? " near" : ""}`} role="img" aria-label={label} title={label}>
      <i style={{ width: `${Math.min(1, ratio) * 100}%` }} />
    </div>
  );
}

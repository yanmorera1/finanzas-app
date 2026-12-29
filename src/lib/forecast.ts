import type { Summary, Tx } from "./api";
import { daysIn } from "./format";

export interface DayAhead {
  date: string; n: number;
  /** Lo que queda del ingreso del mes al terminar el día. */
  left: number;
  /** Lo que sale ese día: gastado si ya pasó, por pagar si no. */
  out: number;
  names: string[];
}

/** Cómo baja el ingreso día a día: lo gastado, los pagos en su fecha y lo que falta del gasto variable, repartido parejo. */
export function forecast(s: Summary, txs: Tx[], now: string): DayAhead[] {
  const days = daysIn(s.month);
  const first = `${s.month}-01`;
  const last = `${s.month}-${days}`;
  const clamp = (date: string) => (date < first ? first : date > last ? last : date);
  const expenses = txs.filter((t) => t.kind === "expense" && t.status !== "ignored").map((t) => ({ date: clamp(t.date), amount: t.amount, name: t.merchant ?? t.category ?? "Gasto" }));
  // Lo vencido sin pagar sale hoy, y lo que no tiene fecha, al final del mes.
  const dues = s.commitments.map((c) => ({ date: clamp(c.due_date && c.due_date < now ? now : c.due_date ?? last), amount: c.amount, name: c.name }));
  const variable = s.categories.filter((c) => !c.fixed).reduce((sum, c) => sum + Math.max(0, c.budget - c.spent), 0);
  const start = clamp(now);
  const remaining = now > last ? 0 : days - Number(start.slice(8)) + 1;
  let left = s.income;
  return Array.from({ length: days }, (_, i) => {
    const date = `${s.month}-${String(i + 1).padStart(2, "0")}`;
    const items = [...expenses, ...dues].filter((x) => x.date === date);
    const out = items.reduce((sum, x) => sum + x.amount, 0);
    left -= out + (remaining && date >= start ? variable / remaining : 0);
    return { date, n: i + 1, left: Math.round(left), out, names: items.map((x) => x.name) };
  });
}

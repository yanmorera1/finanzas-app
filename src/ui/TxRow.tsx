import type { Tx } from "../lib/api";
import { money } from "../lib/format";

export const txName = (t: Tx) => t.merchant ?? t.note ?? t.category ?? (t.kind === "transfer" ? `A ${t.counter_account}` : "Gasto sin nombre");

export function TxRow({ t, edit }: { t: Tx; edit: (t: Tx) => void }) {
  return (
    <button className="tx" onClick={() => edit(t)}>
      <span className="tx-name">
        {txName(t)}
        <small>{t.kind === "transfer" ? `${t.account} a ${t.counter_account}` : `${t.merchant || t.note ? `${t.category ?? "Sin categoría"}, ` : ""}${t.account}`}</small>
      </span>
      <span className={`num ${t.kind === "income" || t.amount < 0 ? "good" : t.kind === "transfer" ? "muted" : ""}`}>
        {t.kind === "income" || t.amount < 0 ? "+" : ""}{money(Math.abs(t.amount))}
      </span>
    </button>
  );
}

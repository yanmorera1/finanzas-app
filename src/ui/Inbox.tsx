import { useState } from "react";
import { call, useData, type Account, type Category, type Pending, type Tx } from "../lib/api";
import { day, money, moneyInput, parseMoney } from "../lib/format";
import { Card } from "./charts";
import { CategorySelect, Dialog, Field, Form, MoneyInput } from "./ui";
import { Icon } from "./Icon";

/** Gastos que aún no se sabe a qué presupuesto van. No aparece si no hay ninguno. */
export function Inbox({ edit }: { edit?: (t: Tx) => void }) {
  const pending = useData<Pending[]>("tx_pending");
  const categories = useData<Category[]>("categories");
  const accounts = useData<Account[]>("accounts");
  if (!pending?.length || !categories || !accounts) return null;
  const total = pending.reduce((sum, p) => sum + p.tx.amount, 0);
  return (
    <Card className="inbox" title={`Por clasificar (${pending.length})`}
      note={`${money(total)} ya cuentan como gastados, pero aún no en su presupuesto.`}>
      {pending.map((p) => <Row key={p.tx.id} pending={p} categories={categories} accounts={accounts} edit={edit} />)}
    </Card>
  );
}

function Row({ pending: { tx, suggestions }, categories, accounts, edit }: {
  pending: Pending; categories: Category[]; accounts: Account[]; edit?: (t: Tx) => void;
}) {
  const [remember, setRemember] = useState(false);
  const [splitting, setSplitting] = useState(false);
  const [error, setError] = useState<string>();
  const pick = (categoryId: number) => call("tx_categorize", { id: tx.id, categoryId, remember }).catch((e) => setError(String(e)));
  return (
    <div className="unsorted">
      <div className="unsorted-head">
        <span className="tx-name">{tx.merchant ?? tx.note ?? "Gasto sin nombre"}<small>{day(tx.date)}, {tx.account}</small></span>
        <b className="num">{money(tx.amount)}</b>
      </div>
      <div className="choices">
        {suggestions.map((s) => <button key={s.category_id} className="chip" title={s.reason} onClick={() => pick(s.category_id)}>{s.name}</button>)}
        <CategorySelect categories={categories} value={null} empty={suggestions.length ? "Otra categoría" : "Elige categoría"} label="Categoría"
          onChange={(id) => id && void pick(id)} />
        {tx.amount > 0 && (
          <select aria-label="No es un gasto" value="" onChange={(e) => void call("tx_transfer", { id: tx.id, accountId: Number(e.target.value) }).catch((e) => setError(String(e)))}>
            <option value="">No es un gasto</option>
            {accounts.filter((a) => a.id !== tx.account_id && a.type !== "loan").map((a) => (
              <option key={a.id} value={a.id}>{a.type === "credit_card" ? `Pagué la tarjeta ${a.name}` : `Lo pasé a ${a.name}`}</option>
            ))}
          </select>
        )}
        {tx.amount > 0 && <button onClick={() => setSplitting(true)}><Icon name="split" />Dividir</button>}
        {edit && <button onClick={() => edit(tx)}><Icon name="edit" />Editar</button>}
      </div>
      {suggestions[0] && <small>{suggestions[0].name}: {suggestions[0].reason.toLowerCase()}.</small>}
      {tx.merchant && (
        <label className="check"><input type="checkbox" checked={remember} onChange={(e) => setRemember(e.target.checked)} />
          Usar siempre la que elija para {tx.merchant}
        </label>
      )}
      {error && <p className="error">{error}</p>}
      {splitting && <SplitDialog tx={tx} categories={categories} onClose={() => setSplitting(false)} />}
    </div>
  );
}

/** Un solo pago que cubre varios presupuestos. La última parte toma lo que falte. */
export function SplitDialog({ tx, categories, onClose }: { tx: Pick<Tx, "id" | "amount" | "category_id">; categories: Category[]; onClose: () => void }) {
  const [parts, setParts] = useState<{ category: number | null; text: string }[]>([{ category: tx.category_id, text: "" }, { category: null, text: "" }]);
  const taken = parts.slice(0, -1).reduce((sum, p) => sum + (parseMoney(p.text) ?? 0), 0);
  const left = tx.amount - taken;
  const set = (n: number, patch: Partial<(typeof parts)[number]>) => setParts(parts.map((p, k) => (k === n ? { ...p, ...patch } : p)));
  const save = async () => {
    if (parts.some((p) => p.category === null)) throw new Error("Elige la categoría de cada parte");
    await call("tx_split", {
      id: tx.id, parts: parts.map((p, n) => ({ category_id: p.category, amount: n === parts.length - 1 ? left : parseMoney(p.text) ?? 0 })),
    });
    onClose();
  };
  return (
    <Dialog title={`Dividir ${money(tx.amount)}`} onClose={onClose}>
      <Form submit={save} action="Dividir" onCancel={onClose}
        extra={<button type="button" onClick={() => setParts([...parts.slice(0, -1), { category: null, text: "" }, parts.at(-1)!])}><Icon name="plus" />Agregar parte</button>}>
        {parts.map((p, n) => (
          <div className="row" key={n}>
            <Field label={`Parte ${n + 1}`}>
              <CategorySelect categories={categories} value={p.category} onChange={(id) => set(n, { category: id })} empty="Elige categoría" />
            </Field>
            <Field label={n === parts.length - 1 ? "Lo que queda" : "Monto"}>
              {n === parts.length - 1
                ? <output className={left > 0 ? "num" : "num bad"}>{left < 0 ? `Te pasas por ${money(-left)}` : `$ ${moneyInput(left)}`}</output>
                : <MoneyInput value={p.text} onChange={(text) => set(n, { text })} autoFocus={n === 0} />}
            </Field>
          </div>
        ))}
      </Form>
    </Dialog>
  );
}

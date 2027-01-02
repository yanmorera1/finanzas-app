import { useEffect, useState } from "react";
import { call, useData, type Account, type Bill, type Debt, type Due, type MonthPlan } from "../lib/api";
import { day, daysBetween, money, moneyInput, parseMoney, shortMonth, today } from "../lib/format";
import type { TxDraft } from "./TxForm";
import { AccountSelect, Dialog, Field, Form, MoneyInput } from "./ui";
import { Icon } from "./Icon";

export function when(due: Due): string {
  if (due.status === "paid") return `${due.paid_on ? `Pagado el ${day(due.paid_on)}` : "Pagado"}${due.from_mail ? ", visto en el correo" : ""}`;
  const days = daysBetween(today(), due.due_date);
  if (days < 0) return `Sin marcar, venció hace ${-days} ${days === -1 ? "día" : "días"}`;
  return days === 0 ? "Vence hoy" : days === 1 ? "Vence mañana" : `Faltan ${days} días`;
}

/** Pagos en orden, con dónde buscar el comprobante y el botón para marcarlos. */
export function DueList({ dues, register, hints = false, compact = false, edit }: {
  dues: Due[]; register: (d: TxDraft) => void; hints?: boolean; /** Una línea por pago. */ compact?: boolean; edit?: (billId: number) => void;
}) {
  const [editing, setEditing] = useState<Due>();
  const [done, setDone] = useState<Due>();
  const [error, setError] = useState<string>();
  useEffect(() => {
    if (!done) return;
    const hide = setTimeout(() => setDone(undefined), 9000);
    return () => clearTimeout(hide);
  }, [done]);

  const attempt = (work: Promise<unknown>, then?: () => void) =>
    work.then(() => { setError(undefined); then?.(); }, (e) => setError(String(e)));
  const undo = (d: Due) => attempt(call("bill_unpay", { id: d.bill_id, period: d.period }), () => setDone(undefined));
  const toggle = (d: Due) => {
    if (d.bill_id === null) {
      return register({ kind: "expense", amount: d.amount ?? undefined, category_id: d.category_id });
    }
    if (d.status === "paid") return void undo(d);
    void attempt(call("bill_pay", { id: d.bill_id, period: d.period, date: today(), amount: d.amount, accountId: null }), () => setDone(d));
  };
  return (
    <>
      {error && <p className="error" role="alert">{error}</p>}
      <ul className={compact ? "dues compact" : "dues"}>
        {dues.map((d) => (
          <li className={`due ${d.status}`} key={`${d.bill_id}${d.name}${d.period}`}>
            <input type="checkbox" className="round" checked={d.status === "paid"} onChange={() => toggle(d)}
              disabled={d.status === "paid" && (d.bill_id === null || !d.paid_on)}
              aria-label={`${d.name}: pagado`} title={d.status === "paid" ? "Quita la marca y el movimiento que la respalda" : "Marcar como pagado"} />
            <time dateTime={d.due_date}><b>{Number(d.due_date.slice(8))}</b>{shortMonth(d.due_date).split(" ")[0]}</time>
            <div>
              <b>{d.name}</b>
              {(!compact || d.status === "late" || d.status === "today") && <small className={d.status === "late" ? "bad" : ""}>{when(d)}</small>}
              {hints && d.hint && d.status !== "paid" && <small className="where">{d.hint}</small>}
            </div>
            <span className={d.amount === null && !d.paid_amount ? "num muted" : "num"}>
              {d.paid_amount ? money(d.paid_amount) : d.amount === null ? "Según extracto" : money(d.amount)}
            </span>
            {edit && (d.bill_id !== null
              ? <button className="icon" onClick={() => edit(d.bill_id!)} aria-label={`Editar ${d.name}`} title="Editar">
                  <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 20l1.200-4.600L16 4.600a2 2 0 0 1 2.800 0l.6.6a2 2 0 0 1 0 2.800L8.600 18.800zM14 6.600l3.400 3.400" /></svg>
                </button>
              : <span className="icon" />)}
          </li>
        ))}
      </ul>
      {done && (
        <div className="toast glass" role="status">
          <span>{done.name} quedó pagado{done.amount !== null && ` por ${money(done.amount)}`}, con fecha de hoy.</span>
          <button onClick={() => { setEditing(done); setDone(undefined); }}><Icon name="edit" />Cambiar</button>
          <button onClick={() => void undo(done)}><Icon name="undo" />Deshacer</button>
        </div>
      )}
      {editing && <PayDialog due={editing} onClose={() => setEditing(undefined)} />}
    </>
  );
}

/** Corrige el monto, la fecha o la cuenta de un pago recién marcado. */
function PayDialog({ due, onClose }: { due: Due; onClose: () => void }) {
  const accounts = useData<Account[]>("accounts");
  const bills = useData<Bill[]>("bills");
  const bill = bills?.find((b) => b.id === due.bill_id);
  if (!accounts || !bill) return null;
  return <PayFields due={due} bill={bill} accounts={accounts} onClose={onClose} />;
}

function PayFields({ due, bill, accounts, onClose }: { due: Due; bill: Bill; accounts: Account[]; onClose: () => void }) {
  const [text, setText] = useState(due.amount ? moneyInput(due.amount) : "");
  const [date, setDate] = useState(today());
  const [account, setAccount] = useState(
    bill.account_id ?? accounts.find((a) => a.type === "savings")?.id ?? accounts[0]?.id ?? null,
  );
  const save = async () => {
    const amount = parseMoney(text);
    if (!bill.card && !amount) throw new Error("Escribe cuánto pagaste");
    if (!date) throw new Error("Elige la fecha");
    await call("bill_unpay", { id: bill.id, period: due.period });
    await call("bill_pay", { id: bill.id, period: due.period, date, amount, accountId: account });
    onClose();
  };
  return (
    <Dialog title={`Pago de ${due.name}`} onClose={onClose}>
      <Form submit={save} action="Guardar" onCancel={onClose}>
        <div className="row">
          <Field label={bill.card ? "Monto (opcional)" : "Monto"}><MoneyInput value={text} onChange={setText} autoFocus /></Field>
          <Field label="Fecha del pago"><input type="date" value={date} onChange={(e) => setDate(e.target.value)} /></Field>
        </div>
        {!bill.card && <Field label="Pagado con"><AccountSelect accounts={accounts} value={account} onChange={setAccount} /></Field>}
        {bill.card && <p className="hint">Solo marca el pago. No suma al gasto, porque cada compra con la tarjeta ya cuenta por su lado.</p>}
        {due.hint && <p className="hint">Comprobante: {due.hint}</p>}
      </Form>
    </Dialog>
  );
}

export const newBill: Bill = {
  id: 0, name: "", plan_item_id: null, card: false, debt_id: null, account_id: null, due_day: 1, every: 1, first_month: "", mail_from: null,
  mail_subject: null, mail_text: null, mail_amount: false, mail_usd: false, hint: null, active: true,
};

/** Lo que se paga y aún no está en el calendario: gastos del presupuesto y tarjetas. */
function Payable({ bill, bills, month, set }: { bill: Bill; bills: Bill[]; month: string; set: (b: Partial<Bill>) => void }) {
  const plan = useData<MonthPlan>("month_plan", { month });
  const debts = useData<Debt[]>("debts");
  if (!plan || !debts) return null;
  const items = plan.lines.filter((l) => l.side === "expense" && !bills.some((b) => b.plan_item_id === l.item_id));
  const cards = debts.filter((d) => d.type === "credit_card" && !bills.some((b) => b.card && b.debt_id === d.id));
  const pick = (value: string) => {
    const [kind, id] = [value[0], Number(value.slice(1))];
    const loan = debts.find((d) => d.item_id === id);
    if (kind === "c") set({ card: true, debt_id: id, plan_item_id: null, name: `Tarjeta ${cards.find((d) => d.id === id)!.name}` });
    else set({ card: false, debt_id: loan?.id ?? null, plan_item_id: id, name: items.find((l) => l.item_id === id)!.name });
  };
  return (
    <Field label="Qué se paga" hint={items.length + cards.length ? undefined : "Todo lo de tu presupuesto ya está. Agrega primero el gasto en Presupuesto."}>
      <select value={bill.card ? `c${bill.debt_id}` : bill.plan_item_id ? `i${bill.plan_item_id}` : ""} onChange={(e) => pick(e.target.value)}>
        <option value="" disabled>Elige un gasto o una tarjeta</option>
        {items.map((l) => <option key={l.item_id} value={`i${l.item_id}`}>{l.name}</option>)}
        {cards.map((d) => <option key={`c${d.id}`} value={`c${d.id}`}>Tarjeta {d.name}</option>)}
      </select>
    </Field>
  );
}

export function BillDialog({ bill, bills, month, onClose }: { bill: Bill; bills: Bill[]; month: string; onClose: () => void }) {
  const accounts = useData<Account[]>("accounts");
  const [first, setFirst] = useState(today());
  const [b, setB] = useState(bill);
  const [due, setDue] = useState(String(bill.due_day));
  const set = (patch: Partial<Bill>) => setB({ ...b, ...patch });
  if (!accounts) return null;
  const save = async () => {
    if (!b.id && !b.name) throw new Error("Elige qué se paga");
    if (!b.id && !first) throw new Error("Elige la fecha del próximo pago");
    const day = b.id ? Number(due) : Number(first.slice(8));
    if (!(day >= 1 && day <= 31)) throw new Error("El día va de 1 a 31");
    await call("bill_save", { bill: { ...b, due_day: day, first_month: b.first_month || first.slice(0, 7) } });
    onClose();
  };
  const text = (key: "mail_from" | "mail_subject" | "mail_text") => ({
    value: b[key] ?? "", onChange: (e: { target: { value: string } }) => set({ [key]: e.target.value || null }),
  });
  return (
    <Dialog title={bill.name || "Agregar pago"} onClose={onClose}>
      <Form submit={save} action="Guardar" onCancel={onClose}>
        {!b.id && <Payable bill={b} bills={bills} month={month} set={set} />}
        <div className="row">
          {!b.id ? <Field label="Próximo pago"><input type="date" value={first} onChange={(e) => setFirst(e.target.value)} /></Field>
          : <Field label="Día del mes"><input inputMode="numeric" value={due} onChange={(e) => setDue(e.target.value.replace(/\D/g, "").slice(0, 2))} autoFocus /></Field>}
          <Field label="Se paga">
            <select value={b.every} onChange={(e) => set({ every: Number(e.target.value) })}>
              {[[1, "Cada mes"], [2, "Cada dos meses"], [3, "Cada tres meses"], [6, "Cada seis meses"], [12, "Cada año"]].map(([n, name]) => (
                <option key={n} value={n}>{name}</option>
              ))}
            </select>
          </Field>
          {!b.card && (
            <Field label="Con"><AccountSelect accounts={accounts} value={b.account_id} onChange={(id) => set({ account_id: id })} empty="Elige una" /></Field>
          )}
        </div>
        <h3>Cómo reconocer el comprobante</h3>
        <Field label="Remitente" hint="Si lo dejas vacío, este pago se marca a mano."><input {...text("mail_from")} /></Field>
        <div className="row">
          <Field label="El asunto contiene"><input {...text("mail_subject")} /></Field>
          <Field label="El correo menciona"><input {...text("mail_text")} /></Field>
        </div>
        <Field label="Pista que ves en la lista"><input value={b.hint ?? ""} onChange={(e) => set({ hint: e.target.value || null })} /></Field>
        <label className="check"><input type="checkbox" checked={b.active} onChange={(e) => set({ active: e.target.checked })} />Mostrar en el calendario y avisar</label>
      </Form>
    </Dialog>
  );
}

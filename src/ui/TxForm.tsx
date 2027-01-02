import { useState } from "react";
import { call, useData, type Account, type Category, type Debt, type Tx, type TxInput, type TxKind } from "../lib/api";
import { fullDate, moneyInput, monthName, parseMoney, today } from "../lib/format";
import { SplitDialog } from "./Inbox";
import { AccountSelect, CategorySelect, Dialog, Field, Form, MoneyInput } from "./ui";
import { Icon } from "./Icon";

export type TxDraft = Partial<Tx>;

export function TxDialog({ draft, onClose }: { draft: TxDraft; onClose: () => void }) {
  const accounts = useData<Account[]>("accounts");
  const categories = useData<Category[]>("categories");
  const debts = useData<Debt[]>("debts");
  const start = useData<string>("start_month");
  if (!accounts || !categories || !debts || !start) return null;
  // La cuenta de una deuda eliminada sigue en sus movimientos.
  const gone = ([[draft.account_id, draft.account], [draft.counter_account_id, draft.counter_account]] as const)
    .flatMap(([id, name]) => (id && name && !accounts.some((a) => a.id === id) ? [{ id, name, type: "other" }] : []));
  return <TxFields draft={draft} start={start} debts={debts} accounts={[...accounts, ...gone]} categories={categories} onClose={onClose} />;
}

function TxFields({ draft, start, debts, accounts, categories, onClose }: {
  draft: TxDraft; start: string; debts: Debt[]; accounts: Account[]; categories: Category[]; onClose: () => void;
}) {
  const [kind, setKind] = useState<TxKind>(draft.kind ?? "expense");
  const [amount, setAmount] = useState(draft.amount ? moneyInput(draft.amount) : "");
  const [refund, setRefund] = useState((draft.amount ?? 0) < 0);
  const [date, setDate] = useState(draft.date ?? today());
  const [account, setAccount] = useState(draft.account_id ?? accounts.find((a) => a.type === "savings")?.id ?? accounts[0].id);
  const [counter, setCounter] = useState<number | null>(draft.counter_account_id ?? null);
  const [category, setCategory] = useState<number | null>(draft.category_id ?? null);
  const [merchant, setMerchant] = useState(draft.merchant ?? "");
  const [note, setNote] = useState(draft.note ?? "");
  const [confirming, setConfirming] = useState(false);
  const [splitting, setSplitting] = useState(false);

  const card = kind === "expense" && !draft.id ? debts.find((d) => d.type === "credit_card" && d.account_id === account) : undefined;

  const save = async () => {
    const cents = parseMoney(amount);
    if (!cents) throw new Error("Escribe un monto mayor que cero");
    const input: TxInput = {
      date, kind, amount: kind === "expense" && refund ? -cents : cents, account_id: account,
      counter_account_id: kind === "transfer" ? counter : null,
      category_id: kind === "transfer" ? null : category,
      merchant: merchant || null, note: note || null,
    };
    await call("tx_save", { id: draft.id ?? null, input });
    onClose();
  };
  const remove = async () => {
    if (!confirming) return setConfirming(true);
    await call("tx_delete", { id: draft.id });
    onClose();
  };
  const pick = (k: TxKind) => {
    setKind(k);
    setCategory(k === "income" ? categories.find((c) => c.name === "Salario")?.id ?? null : null);
  };

  if (splitting) {
    return <SplitDialog tx={{ id: draft.id!, amount: draft.amount!, category_id: draft.category_id ?? null }} categories={categories} onClose={onClose} />;
  }
  return (
    <Dialog title={draft.id ? "Editar movimiento" : "Registrar movimiento"} onClose={onClose}>
      <Form submit={save} action="Guardar" onCancel={onClose} extra={draft.id && (
        <>
          <button type="button" className="danger" onClick={remove}><Icon name="trash" />{confirming ? "Confirmar: eliminar" : "Eliminar"}</button>
          {draft.kind === "expense" && draft.amount! > 0 && <button type="button" onClick={() => setSplitting(true)}><Icon name="split" />Dividir</button>}
        </>
      )}>
        <div className="segmented" role="radiogroup" aria-label="Tipo de movimiento">
          {([["expense", "Gasto"], ["income", "Ingreso"], ["transfer", "Traslado"]] as const).map(([k, name]) => (
            <label key={k}><input type="radio" name="kind" checked={kind === k} onChange={() => pick(k)} /><span>{name}</span></label>
          ))}
        </div>
        <Field label="Monto"><MoneyInput value={amount} onChange={setAmount} autoFocus /></Field>
        {kind !== "transfer" && (
          <Field label={kind === "income" ? "Tipo de ingreso" : "Categoría"}>
            <CategorySelect categories={categories} value={category} onChange={setCategory} income={kind === "income"}
              empty={kind === "income" ? "Elige una" : "Decidir después"} />
          </Field>
        )}
        <div className="row">
          <Field label={kind === "income" ? "Llegó a" : kind === "transfer" ? "Desde" : "Pagado con"}>
            <AccountSelect accounts={accounts} value={account} onChange={setAccount} />
          </Field>
          {kind === "transfer" && (
            <Field label="Hacia"><AccountSelect accounts={accounts} value={counter} onChange={setCounter} empty="Elige una" /></Field>
          )}
          <Field label="Fecha"><input type="date" value={date} onChange={(e) => setDate(e.target.value)} /></Field>
        </div>
        {kind !== "transfer" && !draft.id && date && date < start && (
          <p className="hint">El registro mensual empieza en {monthName(start)}. Con esta fecha queda en Movimientos, fuera de ese presupuesto.</p>
        )}
        {card?.balance_date && date && date <= card.balance_date && (
          <p className="hint">Confirmaste el saldo de {card.name} el {fullDate(card.balance_date)}, así que esta compra no lo sube. Si falta, corrígelo en Deudas con «Actualizar».</p>
        )}
        {kind === "transfer" && <p className="hint">Pagar una tarjeta es un traslado hacia ella: la compra ya contó como gasto.</p>}
        {kind === "expense" && (
          <Field label="Comercio (opcional)"><input value={merchant} onChange={(e) => setMerchant(e.target.value)} /></Field>
        )}
        <Field label="Nota (opcional)"><input value={note} onChange={(e) => setNote(e.target.value)} /></Field>
        {kind === "expense" && (
          <label className="check"><input type="checkbox" checked={refund} onChange={(e) => setRefund(e.target.checked)} />Es una devolución</label>
        )}
      </Form>
    </Dialog>
  );
}

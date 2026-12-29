import { useState } from "react";
import { call, type Debt, type NewDebt } from "../lib/api";
import { moneyInput, parseMoney, parseRate, rateInput } from "../lib/format";
import { Dialog, Field, Form, MoneyInput } from "./ui";

export interface DebtText { balance: string; limit: string; rate: string; installment: string; charges: string; due: string }
export const noDebt: DebtText = { balance: "", limit: "", rate: "", installment: "", charges: "", due: "" };

export function newDebt(name: string, type: NewDebt["type"], t: DebtText): NewDebt {
  const loan = type === "loan";
  return {
    name, type, balance: parseMoney(t.balance) ?? 0, credit_limit: loan ? null : parseMoney(t.limit), rate_ea: parseRate(t.rate),
    installment: loan ? parseMoney(t.installment) : null, charges: loan ? parseMoney(t.charges) ?? 0 : 0, due_day: t.due ? Number(t.due) : null,
  };
}

/** `budgeted`: la cuota ya está en el presupuesto y se cambia allá. */
export function DebtFields({ text, set, loan, budgeted = false }: { text: DebtText; set: (t: DebtText) => void; loan: boolean; budgeted?: boolean }) {
  const on = (key: keyof DebtText) => (value: string) => set({ ...text, [key]: value });
  return (
    <>
      <div className="row">
        {loan
          ? !budgeted && <Field label="Cuota mensual"><MoneyInput value={text.installment} onChange={on("installment")} /></Field>
          : <Field label="Cupo"><MoneyInput value={text.limit} onChange={on("limit")} /></Field>}
        <Field label="Tasa anual (%)"><input inputMode="decimal" value={text.rate} onChange={(e) => on("rate")(e.target.value)} /></Field>
        <Field label="Día de pago"><input inputMode="numeric" value={text.due} onChange={(e) => on("due")(e.target.value.replace(/\D/g, "").slice(0, 2))} /></Field>
      </div>
      {loan && (
        <Field label="Seguro y otros cargos de la cuota" hint="Lo que cobran cada mes y no baja la deuda. Está en el plan de pagos del banco."><MoneyInput value={text.charges} onChange={on("charges")} /></Field>
      )}
    </>
  );
}

export function DebtDialog({ debt, onClose }: { debt: Debt | null; onClose: () => void }) {
  const [name, setName] = useState("");
  const [type, setType] = useState<Debt["type"]>(debt?.type ?? "loan");
  const before: DebtText = debt ? {
    balance: moneyInput(debt.balance), limit: debt.credit_limit === null ? "" : moneyInput(debt.credit_limit), rate: rateInput(debt.rate_ea),
    installment: "", charges: debt.charges ? moneyInput(debt.charges) : "", due: debt.due_day === null ? "" : String(debt.due_day),
  } : noDebt;
  const [text, setText] = useState(before);
  const save = async () => {
    const cents = parseMoney(text.balance);
    if (cents === null) throw new Error("Escribe el saldo");
    if (!debt) await call("debt_create", { debt: newDebt(name, type, text) });
    else {
      await call("debt_update", {
        edit: {
          id: debt.id, balance: text.balance === before.balance ? null : cents, credit_limit: parseMoney(text.limit),
          rate_ea: parseRate(text.rate), due_day: text.due ? Number(text.due) : null, installment: parseMoney(text.installment),
          charges: text.charges === before.charges ? null : parseMoney(text.charges) ?? 0,
        },
      });
    }
    onClose();
  };
  return (
    <Dialog title={debt?.name ?? "Agregar deuda"} onClose={onClose}>
      <Form submit={save} action="Guardar" onCancel={onClose}>
        {!debt && (
          <div className="row">
            <Field label="Nombre"><input value={name} onChange={(e) => setName(e.target.value)} autoFocus /></Field>
            <Field label="Tipo">
              <select value={type} onChange={(e) => setType(e.target.value as Debt["type"])}>
                <option value="loan">Crédito</option><option value="credit_card">Tarjeta de crédito</option>
              </select>
            </Field>
          </div>
        )}
        <Field label="Saldo de hoy" hint={debt ? "Si lo cambias, queda como saldo confirmado de hoy." : undefined}>
          <MoneyInput value={text.balance} onChange={(balance) => setText({ ...text, balance })} autoFocus={Boolean(debt)} />
        </Field>
        <DebtFields text={text} set={setText} loan={type === "loan"} budgeted={Boolean(debt && debt.item_id !== null)} />
        {debt && debt.item_id !== null && <p className="hint">La cuota se cambia en Presupuesto, dentro de Créditos.</p>}
        {!debt && type === "loan" && <p className="hint">La cuota entra al presupuesto y, si pones el día, al calendario de pagos.</p>}
      </Form>
    </Dialog>
  );
}

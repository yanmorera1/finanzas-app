import { useState } from "react";
import { call, useData, type Account, type Bank } from "../lib/api";
import { Card } from "./charts";
import { Dialog, Field, Form } from "./ui";
import { Icon } from "./Icon";

/** De qué bancos se leen los avisos y a qué cuentas van. */
export function Banks() {
  const accounts = useData<Account[]>("accounts");
  const banks = useData<Bank[]>("banks");
  const [editing, setEditing] = useState<Bank>();
  if (!banks || !accounts) return null;
  return (
    <Card title="Bancos" action={<button onClick={() => setEditing({ id: null, name: "", senders: [], account_id: null, card_id: null, active: true })}><Icon name="plus" />Agregar banco</button>}
      note="Activa los que uses. Si el tuyo no está, agrégalo con la dirección desde la que te avisa. Los avisos que no pueda leer aparecen en Mes, en la vista Pagos, para que los agregues a mano.">
      {banks.map((b) => (
        <div className="condition" key={b.id}>
          <input type="checkbox" checked={b.active} aria-label={`Leer avisos de ${b.name}`} onChange={(e) => void call("bank_save", { bank: { ...b, active: e.target.checked } })} />
          <button className="value-row tall" onClick={() => setEditing(b)}><span>{b.name}</span><small>{b.senders.join(", ")}</small></button>
        </div>
      ))}
      {editing && <BankDialog bank={editing} accounts={accounts} onClose={() => setEditing(undefined)} />}
    </Card>
  );
}

function BankDialog({ bank, accounts, onClose }: { bank: Bank; accounts: Account[]; onClose: () => void }) {
  const [b, setB] = useState(bank);
  const [senders, setSenders] = useState(bank.senders.join(", "));
  const save = async () => {
    await call("bank_save", { bank: { ...b, senders: senders.split(/[\s,;]+/) } });
    onClose();
  };
  const remove = async () => {
    await call("bank_delete", { id: b.id });
    onClose();
  };
  const pick = (key: "account_id" | "card_id", list: Account[], empty: string) => (
    <select value={b[key] ?? ""} onChange={(e) => setB({ ...b, [key]: Number(e.target.value) || null })}>
      <option value="">{empty}</option>
      {list.map((a) => <option key={a.id} value={a.id}>{a.name}</option>)}
    </select>
  );
  return (
    <Dialog title={bank.name || "Agregar banco"} onClose={onClose}>
      <Form submit={save} action="Guardar" onCancel={onClose} extra={b.id && <button type="button" className="danger" onClick={remove}><Icon name="trash" />Eliminar</button>}>
        <Field label="Nombre"><input value={b.name} onChange={(e) => setB({ ...b, name: e.target.value })} autoFocus={!b.id} /></Field>
        <Field label="Desde dónde te escribe" hint="Una o varias direcciones, o el dominio del banco, separadas por comas. Míralo en un aviso que ya te haya llegado.">
          <input value={senders} placeholder="avisos@mibanco.com" onChange={(e) => setSenders(e.target.value)} />
        </Field>
        <div className="row">
          <Field label="Pagos y transferencias salen de">{pick("account_id", accounts.filter((a) => a.type !== "credit_card" && a.type !== "loan"), "La cuenta principal")}</Field>
          <Field label="Compras a crédito van a">{pick("card_id", accounts.filter((a) => a.type === "credit_card"), "La tarjeta con su nombre")}</Field>
        </div>
        <label className="check"><input type="checkbox" checked={b.active} onChange={(e) => setB({ ...b, active: e.target.checked })} />Leer sus avisos</label>
      </Form>
    </Dialog>
  );
}

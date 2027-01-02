import { useState } from "react";
import { call, useData, type Debt, type Project } from "../lib/api";
import { fullDate, money, monthName, percent } from "../lib/format";
import { Card } from "../ui/charts";
import { DebtDialog } from "../ui/DebtDialog";
import { canSimulate, Payoff } from "../ui/Payoff";
import type { TxDraft } from "../ui/TxForm";
import { Band, Header, Sea, Views } from "../ui/Sea";
import { Dialog, Form } from "../ui/ui";
import { Icon } from "../ui/Icon";

export function Debts({ register }: { register: (d: TxDraft) => void }) {
  const debts = useData<Debt[]>("debts");
  const [picked, setPicked] = useState<number>();
  const [editing, setEditing] = useState<Debt | null>();
  const [removing, setRemoving] = useState<Debt>();
  if (!debts) return null;
  const d = debts.find((x) => x.id === picked) ?? debts.find(canSimulate) ?? debts[0];
  const all = debts.reduce((sum, x) => sum + Math.max(0, x.balance), 0);
  const today = d && (
    <>
      <Facts d={d} edit={() => setEditing(d)} register={register} />
      {debts.length > 1 && (
        <Card title="Todas tus deudas" action={<span className="num">{money(all)}</span>}>
          {debts.map((x) => (
            <button className="value-row" key={x.id} aria-current={x.id === d.id || undefined} onClick={() => setPicked(x.id)}>
              <span>{x.name}</span><small>{x.type === "loan" ? "Crédito" : "Tarjeta"}</small><span className="num">{money(x.balance)}</span>
            </button>
          ))}
        </Card>
      )}
    </>
  );
  return (
    <>
      <Header>
        {d && <button className="remove" onClick={() => setRemoving(d)} aria-label={`Eliminar ${d.name}`}><Icon name="trash" />Eliminar deuda</button>}
        <button onClick={() => setEditing(null)}><Icon name="plus" />Agregar deuda</button>
        {d?.type === "credit_card" && (
          <button className="main" onClick={() => register({ kind: "expense", account_id: d.account_id })} aria-label={`Agregar compra a ${d.name}`}><Icon name="bag" />Agregar compra</button>
        )}
      </Header>
      {debts.length > 1 && <Views label="Tus deudas" items={debts.map((x) => [x.id, x.name] as const)} value={d.id} onChange={setPicked} />}
      {!d ? (
        <>
          <Sea title="Debes" value={money(0)} />
          <section className="empty">
            <h2>Sin deudas ni tarjetas</h2>
            <p>Agrega un crédito para ver cuándo terminas de pagarlo y simular abonos, o una tarjeta para seguir su saldo.</p>
            <button className="primary" onClick={() => setEditing(null)}><Icon name="plus" />Agregar deuda</button>
          </section>
        </>
      ) : canSimulate(d) ? <Payoff key={d.id} debt={d}>{today}</Payoff> : (
        <>
          <Sea title={`Debes en ${d.name}`} value={money(d.balance)} note={d.credit_limit ? `De ${money(d.credit_limit)} de cupo.` : undefined}>
            {d.credit_limit && (
              <Band label={`Cupo de ${d.name}`} parts={[
                { key: "used", name: "Usado", value: Math.max(0, d.balance), tone: "due" }, { key: "free", name: "Disponible", value: d.credit_limit - Math.max(0, d.balance), tone: "bar" },
              ]} />
            )}
          </Sea>
          <div className="board halves"><div className="col">{today}</div></div>
        </>
      )}
      {editing !== undefined && <DebtDialog debt={editing} onClose={() => setEditing(undefined)} />}
      {removing && <RemoveDialog debt={removing} onClose={() => setRemoving(undefined)} />}
    </>
  );
}

function RemoveDialog({ debt, onClose }: { debt: Debt; onClose: () => void }) {
  const project = useData<Project[]>("projects")?.find((p) => p.debt_id === debt.id);
  const remove = async () => {
    await call("debt_delete", { id: debt.id });
    onClose();
  };
  return (
    <Dialog title={`Eliminar ${debt.name}`} onClose={onClose}>
      <Form submit={remove} action="Eliminar" onCancel={onClose}>
        <p>{debt.balance > 0 ? `Dejas de ver los ${money(debt.balance)} que debes` : "Se quita de tus deudas"}, y se borran su pago del calendario y sus avisos.{debt.item_id !== null && " La cuota sale del presupuesto desde este mes, o desde el próximo si ya la pagaste."}</p>
        {project && <p>El proyecto {project.name} queda sin crédito.</p>}
        <p className="hint">Los movimientos ya registrados se conservan. No se puede deshacer.</p>
      </Form>
    </Dialog>
  );
}

/** Los datos de una deuda, con los botones para corregirlos y registrar un pago. */
export function Facts({ d, edit, register }: { d: Debt; edit: () => void; register: (d: TxDraft) => void }) {
  const rows = [
    ["Saldo", money(d.balance)],
    d.installment !== null && ["Cuota", money(d.installment)],
    d.charges > 0 && [d.charges_estimated ? "Seguro y cargos (estimado)" : "Seguro y cargos", money(d.charges)],
    d.due_day !== null && ["Día de pago", String(d.due_day)],
    ["Tasa anual", d.rate_ea === null ? "Sin dato" : percent(d.rate_ea * 100, 2)],
    d.month_interest ? ["Intereses de este mes", money(d.month_interest)] : false,
    d.balance > 0 && d.installment !== null && ["Terminas", d.payoff ? `${monthName(d.payoff)} (${d.months_left} meses)` : "La cuota no cubre los intereses"],
  ].filter((f): f is string[] => Boolean(f));
  return (
    <Card title="Hoy" action={
      <span>
        <button onClick={edit} aria-label={`Actualizar ${d.name}`}><Icon name="edit" />Actualizar</button>
        {d.balance > 0 && (
          <button aria-label={`Registrar pago de ${d.name}`} onClick={() => register(d.type === "loan"
            ? { kind: "expense", amount: d.installment ?? undefined, category_id: d.category_id }
            : { kind: "transfer", amount: d.balance, counter_account_id: d.account_id })}><Icon name="pay" />Registrar pago</button>
        )}
      </span>
    }>
      <ul className="rows">{rows.map(([k, v]) => <li key={k}><span>{k}</span><span className="num">{v}</span></li>)}</ul>
      {d.type === "loan" && d.balance > 0 && !canSimulate(d) && <p className="note">Pon la cuota y la tasa en «Actualizar» para ver cuándo terminas y simular abonos.</p>}
      {d.balance_date && d.balance > 0 && <small>Saldo confirmado el {fullDate(d.balance_date)}, más los movimientos de los días siguientes.</small>}
    </Card>
  );
}

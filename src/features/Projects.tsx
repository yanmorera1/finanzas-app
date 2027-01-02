import { useState } from "react";
import type { Screen } from "../App";
import { call, useData, type Debt, type Installment, type Project, type Saving } from "../lib/api";
import { addDays, daysBetween, fullDate, money, moneyInput, parseMoney, percent, shortMoney, shortMonth, today } from "../lib/format";
import { feeParts, initialFee, owedBy, paidPct } from "../lib/goal";
import { Bars, Card, Legend, LineChart } from "../ui/charts";
import { Facts } from "./Debts";
import { DebtFields, newDebt, noDebt } from "../ui/DebtDialog";
import { canSimulate, Payoff } from "../ui/Payoff";
import type { TxDraft } from "../ui/TxForm";
import { newSaving, SavingDialog, SOURCES } from "../ui/SavingDialog";
import { Band, Header, Sea, Views } from "../ui/Sea";
import { Dialog, Field, Form, MoneyInput } from "../ui/ui";
import { Icon } from "../ui/Icon";

type Editing = { project: Project } | { saving: Saving } | { installment: Installment | null };

const NEW = 0;

export function Projects({ register, go }: { register: (d: TxDraft) => void; go: (s: Screen) => void }) {
  const projects = useData<Project[]>("projects");
  const debts = useData<Debt[]>("debts");
  const loose = useData<Saving[]>("loose_savings");
  const [picked, setPicked] = useState<number>();
  const [editing, setEditing] = useState<Editing>();
  if (!projects || !debts || !loose) return null;
  const p = picked === NEW ? undefined : projects.find((x) => x.id === picked) ?? projects[0];
  const debt = p && debts.find((d) => d.id === p.debt_id);
  const close = () => setEditing(undefined);
  const edit = (saving: Saving) => setEditing({ saving });
  return (
    <>
      {p && <Header><button onClick={() => setEditing({ project: p })}><Icon name="edit" />Editar proyecto</button></Header>}
      {projects.length > 0 && (
        <Views label="Tus proyectos" items={[...projects.map((x) => [x.id, x.name] as const), [NEW, "Nuevo proyecto"] as const]} value={p?.id ?? NEW} onChange={setPicked} />
      )}
      {!p ? <NewProject debts={debts} onSaved={setPicked} onCancel={projects.length ? () => setPicked(undefined) : undefined} /> : (
        <Board key={p.id} p={p} debt={debt} register={register} go={go} edit={edit} plan={(installment) => setEditing({ installment })} />
      )}
      {loose.length > 0 && (
        <div className="board">
          <Card title="Ahorros sin proyecto" note="Cuentan en tu patrimonio. Ábrelos para ponerles un proyecto."><SavingList savings={loose} edit={edit} /></Card>
        </div>
      )}
      {editing && "project" in editing && (
        <Dialog title="Editar proyecto" onClose={close}>
          <ProjectForm project={editing.project} debts={debts} onClose={close} onSaved={setPicked} />
        </Dialog>
      )}
      {editing && "saving" in editing && <SavingDialog saving={editing.saving} onClose={close} />}
      {editing && "installment" in editing && p && <InstallmentDialog project={p} installment={editing.installment} onClose={close} />}
    </>
  );
}

const STAGES = {
  save: { name: "Estoy ahorrando", hint: "Una meta y una fecha: un viaje, estudio, un carro", saves: true, fee: false, owes: false },
  fee: { name: "Pago una cuota inicial", hint: "Un plan de pagos pactado con un vendedor", saves: true, fee: true, owes: false },
  loan: { name: "Lo pago a crédito", hint: "Algo que ya financiaste y sigues pagando", saves: false, fee: false, owes: true },
};
type Stage = keyof typeof STAGES;

function NewProject({ debts, onSaved, onCancel }: { debts: Debt[]; onSaved: (id: number) => void; onCancel?: () => void }) {
  const [stage, setStage] = useState<Stage>("save");
  return (
    <>
      <Sea title="Un proyecto es algo para lo que juntas plata" value="¿En qué punto está?">
        <div className="stages">
          {(Object.keys(STAGES) as Stage[]).map((key) => (
            <button key={key} className="glass" aria-pressed={key === stage} onClick={() => setStage(key)}>
              <span className={`sketch ${key}`} aria-hidden="true">{key === "fee" ? <><i /><i /><i /></> : Array.from({ length: 9 }, (_, n) => <i key={n} style={{ height: `${((key === "save" ? n + 1 : 9 - n) / 9) * 100}%` }} />)}</span>
              <span><b>{STAGES[key].name}</b>{STAGES[key].hint}</span>
            </button>
          ))}
        </div>
      </Sea>
      <div className="board halves">
        <div className="col">
          <Card title="Nuevo proyecto"><ProjectForm key={stage} project={null} start={STAGES[stage]} debts={debts} onClose={onCancel} onSaved={onSaved} /></Card>
        </div>
        <div className="col">
          <Card title="Puede cambiar de etapa">
            <p>Un mismo proyecto puede empezar como ahorro, pasar a cuota inicial y terminar como crédito. Conserva todo lo que ya registraste.</p>
            <p className="note">En la etapa de crédito, su deuda también aparece en Deudas, con la simulación de abonos. Un crédito sin proyecto va solo en Deudas.</p>
          </Card>
        </div>
      </div>
    </>
  );
}

function Board({ p, debt, register, go, edit, plan }: {
  p: Project; debt?: Debt; register: (d: TxDraft) => void; go: (s: Screen) => void; edit: (s: Saving) => void; plan: (i: Installment | null) => void;
}) {
  const saved = p.saves && <Saved p={p} edit={edit} />;
  const fee = p.fee && <Fee p={p} plan={plan} />;
  const soon = p.fee && p.upcoming.length > 0 && <Soon p={p} register={register} />;
  const paying = p.fee && feeParts(p).missing + feeParts(p).saved > 0;
  // Mientras quede cuota inicial, esa es la etapa. Después manda el crédito.
  if (debt && !paying) {
    const facts = <Facts d={debt} edit={() => go("Deudas")} register={register} />;
    return (
      <>
        {canSimulate(debt) ? <Payoff debt={debt}>{facts}</Payoff> : (
          <><Sea title={`Debes de ${p.name}`} value={money(debt.balance)} /><div className="board halves"><div className="col">{facts}</div></div></>
        )}
        {(fee || saved) && <div className="board halves"><div className="col">{fee || saved}</div>{fee && saved && <div className="col">{saved}</div>}</div>}
      </>
    );
  }
  if (!p.fee || !p.installments.length) {
    return (
      <>
        <TargetSea p={p} />
        <div className="board halves">
          <div className="col">{fee || saved}</div>
          {fee && saved && <div className="col">{saved}</div>}
        </div>
      </>
    );
  }
  return (
    <>
      <FeeSea p={p} />
      <div className="board thirds">
        <div className="col">{soon || <Card title="Próximos pagos"><p className="muted">No quedan pagos de la cuota inicial.</p></Card>}</div>
        <div className="col">{fee}</div>
        {saved && <div className="col">{saved}</div>}
      </div>
      {p.upcoming.length > 0 && <div className="board"><Coverage goal={p} /></div>}
    </>
  );
}

function FeeSea({ p }: { p: Project }) {
  const parts = feeParts(p);
  const gap = p.paid - owedBy(p, today());
  const left = p.installments.filter((i) => i.paid < i.planned).length;
  const steps = [
    ["Cuota inicial", left ? `${left === 1 ? "Falta" : "Faltan"} ${left} ${left === 1 ? "pago" : "pagos"}` : "Completa"],
    ...(p.closing_date ? [["Firma", fullDate(p.closing_date)]] : []),
    ...(p.loan_projected > 0 ? [["Crédito", money(p.loan_projected)]] : []),
  ];
  return (
    <Sea title="Cuota inicial pagada" value={percent(paidPct(p), 1)}
      note={`${money(parts.paid)} de ${money(parts.fee)}. ${gap === 0 ? "Vas al día con los pagos." : gap < 0 ? `Te faltan ${money(-gap)} para estar al día.` : `Vas ${money(gap)} adelante.`}`}
      side={<ol className="steps">{steps.map(([name, text]) => <li key={name}><span>{name}</span><span>{text}</span></li>)}</ol>}>
      <Band label={`Cómo se cubre la cuota inicial de ${money(parts.fee)}`} parts={[
        { key: "paid", name: "Pagado", value: parts.paid, tone: "sun" },
        { key: "saved", name: "Ahorro disponible", value: parts.saved, tone: "bar" },
        { key: "missing", name: "Falta", value: parts.missing, tone: "deep" },
      ]} />
    </Sea>
  );
}

/** Lo que falta por juntar cuando no hay un plan de pagos. */
function TargetSea({ p }: { p: Project }) {
  const months = p.closing_date ? Math.max(1, Math.ceil(daysBetween(today(), p.closing_date) / 30.4)) : 0;
  const late = p.closing_date !== null && p.closing_date <= today();
  const note = !p.target ? "Ponle un valor al proyecto en «Editar proyecto» para ver cuánto falta."
    : !p.planned_left ? "Ya juntaste todo lo que necesitas."
      : late ? `La fecha que pusiste ya pasó y faltan ${money(p.planned_left)}.`
        : months ? `Para tenerlo el ${fullDate(p.closing_date!)}, guarda ${money(Math.ceil(p.planned_left / months / 100) * 100)} al mes.`
          : `Faltan ${money(p.planned_left)}. Con una fecha en «Editar proyecto» te digo cuánto guardar al mes.`;
  const have = p.saved + p.paid;
  return (
    <Sea title={`Llevas para ${p.name}`} value={p.target ? percent(p.pct, 1) : money(have)} note={note}>
      {p.target > 0 && (
        <Band label={`Avance de ${money(p.target)}`} parts={[
          { key: "paid", name: "Pagado", value: p.paid, tone: "sun" }, { key: "saved", name: "Ahorrado", value: p.saved, tone: "bar" },
          { key: "left", name: "Falta", value: Math.max(0, p.target - have), tone: "deep" },
        ]} />
      )}
    </Sea>
  );
}

function Fee({ p, plan }: { p: Project; plan: (i: Installment | null) => void }) {
  const title = "Cuota inicial";
  if (!p.installments.length) {
    return (
      <Card title={title} action={<button onClick={() => plan(null)}><Icon name="plus" />Agregar pagos</button>}>
        <p className="muted">Escribe los pagos con su fecha y su monto para ver cuánto falta y si los ahorros alcanzan.</p>
      </Card>
    );
  }
  const [fee, owed] = [initialFee(p), owedBy(p, today())];
  return (
    <Card title={title}>
      <ul className="rows">
        <li><span>Debías llevar a hoy</span><span className="num">{money(owed)}</span></li>
        <li><span>Has pagado</span><span className="num">{money(p.paid)}</span></li>
        <li><span>Falta por pagar</span><span className="num">{money(Math.max(0, fee - p.paid))}</span></li>
        <li><b>Total</b><b className="num">{money(fee)}</b></li>
      </ul>
      {p.loan_projected > 0 && (
        <p className="note">El total es {money(p.total)}; los otros {money(p.loan_projected)} quedan para el crédito.</p>
      )}
      <details>
        <summary>Ver y cambiar los {p.installments.length} pagos</summary>
        {p.installments.map((i) => (
          <button className="value-row" key={i.id} onClick={() => plan(i)}>
            <span>{i.label}</span><small>{i.paid >= i.planned ? "Pagado" : fullDate(i.due_date)}</small><span className="num">{money(i.planned)}</span>
          </button>
        ))}
        <div className="change"><span /><button onClick={() => plan(null)}><Icon name="plus" />Agregar pagos</button></div>
      </details>
    </Card>
  );
}

function Soon({ p, register }: { p: Project; register: (d: TxDraft) => void }) {
  return (
    <Card title="Próximos pagos">
      {p.upcoming.slice(0, 6).map((u, n) => (
        <div className="ahead" key={u.date}>
          <div>
            <b>{fullDate(u.date)}</b>
            <small>{u.labels.join(" y ")}</small>
          </div>
          <span className="num">{money(u.amount)}</span>
          {n === 0 && p.category_id !== null && (
            <button onClick={() => register({ kind: "expense", amount: u.amount, category_id: p.category_id })}><Icon name="pay" />Registrar pago</button>
          )}
          {p.saves && (
            <p className={u.shortfall ? "bad" : "muted"}>
              {u.shortfall ? `Tendrás ${money(u.available)} disponibles. Faltan ${money(u.shortfall)}.` : `Lo cubre el ahorro: ${money(u.available)} disponibles.`}
            </p>
          )}
        </div>
      ))}
      {p.upcoming.length > 6 && <p className="note">Y {p.upcoming.length - 6} más, hasta el {fullDate(p.upcoming.at(-1)!.date)}.</p>}
    </Card>
  );
}

function Saved({ p, edit }: { p: Project; edit: (s: Saving) => void }) {
  const sum = (list: Saving[], saved: boolean) => list.reduce((total, x) => (x.saved === saved ? total + x.amount : total), 0);
  const coming = sum(p.savings, false);
  const sources = Object.entries(SOURCES).map(([key, name]) => ({ key, name, value: sum(p.savings.filter((x) => x.source === key), true) }));
  return (
    <Card title="Ahorros" action={<button onClick={() => edit(newSaving(p.id))}><Icon name="plus" />Agregar ahorro</button>}
      note={p.fee ? "Aparte de lo pagado: esta plata sigue siendo tuya hasta que la entregues." : undefined}>
      <p className="debt-balance"><strong>{money(p.saved)}</strong>{coming > 0 && <span className="muted"> y {money(coming)} por llegar</span>}</p>
      <Bars rows={sources.filter((s) => p.savings.some((x) => x.source === s.key))} />
      {p.afc_reserved > 0 && p.closing_date && today() < p.closing_date && (
        <p className="note">Los pagos no cuentan con {money(p.afc_reserved)} de la AFC: es la retención contingente, el 7 % de los aportes, que el banco suele guardar hasta confirmar la compra.</p>
      )}
      {p.locked_after_closing > 0 && (
        <p className="note">{money(p.locked_after_closing)} se liberan después del {fullDate(p.closing_date!)}.</p>
      )}
      <SavingList savings={p.savings} edit={edit} />
    </Card>
  );
}

function SavingList({ savings, edit }: { savings: Saving[]; edit: (s: Saving) => void }) {
  return (
    <div className="savings">
      {Object.entries(SOURCES).map(([key, name]) => ({ key, name, list: savings.filter((s) => s.source === key) })).filter((g) => g.list.length).map((g) => (
        <section key={g.key}>
          <h3>{g.name}</h3>
          {g.list.map((s) => (
            <div className="condition" key={s.id}>
              <input type="checkbox" checked={s.saved} aria-label={`${s.label}: ya ahorrado`}
                onChange={(e) => void call("saving_save", { saving: { ...s, saved: e.target.checked } })} />
              <button className="value-row" onClick={() => edit(s)}>
                <span>{s.label}</span>
                {(s.source === "cdt" || !s.saved) && (
                  <small>{!s.saved ? "Pendiente" : s.available_from ? `Vence el ${fullDate(s.available_from)}` : "Falta cuándo vence: no cuenta para los pagos"}</small>
                )}
                <span className="num">{money(s.amount)}</span>
              </button>
            </div>
          ))}
        </section>
      ))}
    </div>
  );
}

/** Lo pagado contra lo que se debía pagar en cada fecha y, desde hoy, hasta dónde alcanza el ahorro. */
function Coverage({ goal }: { goal: Project }) {
  if (!goal.upcoming.length || !goal.installments.length) return null;
  const now = today();
  const origin = goal.installments[0].due_date;
  const X = (iso: string) => Math.max(0, daysBetween(origin, iso));
  let sum = 0;
  const asked = goal.installments.map((i) => ({ x: X(i.due_date), y: (sum += i.planned) }));
  let sent = 0;
  const paid = goal.installments.filter((i) => i.paid > 0).map((i) => ({ x: Math.min(X(i.due_date), X(now)), y: (sent += i.paid) }));
  let before = goal.paid;
  const have = goal.upcoming.map((u) => {
    const point = { x: X(u.date), y: before + u.available };
    before += u.amount;
    return point;
  });
  const first = { x: Math.min(X(now), have[0].x), y: have[0].y };
  const end = Math.max(X(now), asked.at(-1)!.x) + 20;
  const gap = goal.upcoming.reduce((total, u) => total + u.shortfall, 0);
  const short = goal.upcoming.find((u) => u.shortfall > 0);
  const months = short ? Math.max(1, Math.ceil(daysBetween(now, short.date) / 30)) : 1;
  const note = short
    ? `Con lo ahorrado hoy cubres hasta antes del ${fullDate(short.date)}. Ahí faltan ${money(short.shortfall)}${months > 1 ? `: ${shortMoney(short.shortfall / months)} al mes de aquí a esa fecha` : ""}.`
    : gap === 0 ? "Con lo ahorrado hoy alcanzas a cubrir todos los pagos que faltan." : "";
  const series = [
    { name: "Lo que debes llevar pagado", color: "var(--chart-2)", step: true, points: [{ x: 0, y: 0 }, ...asked] },
    { name: "Lo que has pagado", color: "var(--chart-1)", step: true, area: true, until: X(now), points: [{ x: 0, y: 0 }, ...paid] },
    { name: "Si usas los ahorros", color: "var(--chart-3)", step: true, dashed: true, points: [first, ...have] },
  ];
  return (
    <Card title="Pagado, pedido y lo que alcanzan los ahorros" note={note}>
      <Legend items={series} />
      <LineChart series={series} domain={[0, end]} height={250} label={note} mark={{ x: X(now), text: "Hoy" }}
        xTicks={[0, Math.round(end / 3), Math.round((end * 2) / 3), end]}
        xLabel={(x) => shortMonth(addDays(origin, x))} tipLabel={(x) => fullDate(addDays(origin, x))} />
    </Card>
  );
}

function ProjectForm({ project, start, debts, onClose, onSaved }: {
  project: Project | null; start?: { saves: boolean; fee: boolean; owes: boolean }; debts: Debt[]; onClose?: () => void; onSaved: (id: number) => void;
}) {
  const [name, setName] = useState(project?.name ?? "");
  const [total, setTotal] = useState(project?.total ? moneyInput(project.total) : "");
  const [date, setDate] = useState(project?.closing_date ?? "");
  const [saves, setSaves] = useState(project?.saves ?? start!.saves);
  const [fee, setFee] = useState(project?.fee ?? start!.fee);
  const [owes, setOwes] = useState(project ? project.debt_id !== null : start!.owes);
  const [debtId, setDebtId] = useState(project?.debt_id ?? null);
  const [loan, setLoan] = useState(noDebt);
  const [confirming, setConfirming] = useState(false);
  const loans = debts.filter((d) => d.type === "loan");
  const save = async () => {
    const id = await call<number>("project_save", {
      project: {
        id: project?.id ?? null, name, kind: project?.kind ?? "other", total: parseMoney(total) ?? 0, closing_date: date || null, saves, fee,
        debt_id: owes ? debtId : null, new_loan: owes && debtId === null ? newDebt(`Crédito ${name.trim()}`, "loan", loan) : null,
      },
    });
    onClose?.();
    onSaved(id);
  };
  const remove = async () => {
    if (!confirming) return setConfirming(true);
    await call("project_delete", { id: project!.id });
    onClose?.();
  };
  return (
      <Form submit={save} action={project ? "Guardar" : "Crear proyecto"} onCancel={onClose}
        extra={project && <button type="button" className="danger" onClick={remove}><Icon name="trash" />{confirming ? "Confirmar: eliminar" : "Eliminar"}</button>}>
        <Field label="Nombre"><input value={name} onChange={(e) => setName(e.target.value)} autoFocus={!project} /></Field>
        <div className="row">
          <Field label="Cuánto cuesta (opcional)"><MoneyInput value={total} onChange={setTotal} /></Field>
          <Field label="Para cuándo (opcional)"><input type="date" value={date} onChange={(e) => setDate(e.target.value)} /></Field>
        </div>
        <h3>Qué quieres llevar</h3>
        <label className="check"><input type="checkbox" checked={saves} onChange={(e) => setSaves(e.target.checked)} />Ahorros</label>
        <label className="check"><input type="checkbox" checked={fee} onChange={(e) => setFee(e.target.checked)} />Pagos de la cuota inicial</label>
        <label className="check"><input type="checkbox" checked={owes} onChange={(e) => setOwes(e.target.checked)} />El crédito, porque ya lo estoy pagando</label>
        {owes && (
          <Field label="Crédito" hint="También lo ves en Deudas.">
            <select value={debtId ?? ""} onChange={(e) => setDebtId(Number(e.target.value) || null)}>
              <option value="">Agregar uno nuevo</option>
              {loans.map((d) => <option key={d.id} value={d.id}>{d.name}</option>)}
            </select>
          </Field>
        )}
        {owes && debtId === null && (
          <>
            <Field label="Saldo de hoy"><MoneyInput value={loan.balance} onChange={(balance) => setLoan({ ...loan, balance })} /></Field>
            <DebtFields text={loan} set={setLoan} loan />
          </>
        )}
        {confirming && <p className="note">Se borran el proyecto y su plan de pagos. Los ahorros, los movimientos y el crédito se conservan.</p>}
      </Form>
  );
}

/** Un pago del plan, o varios iguales cada mes. */
function InstallmentDialog({ project, installment, onClose }: { project: Project; installment: Installment | null; onClose: () => void }) {
  const [label, setLabel] = useState(installment?.label ?? "");
  const [amount, setAmount] = useState(installment ? moneyInput(installment.planned) : "");
  const [date, setDate] = useState(installment?.due_date ?? today());
  const [paid, setPaid] = useState(installment?.paid_before ? moneyInput(installment.paid_before) : "");
  const [count, setCount] = useState("1");
  const [budget, setBudget] = useState(true);
  const many = !installment && Number(count) > 1;
  const save = async () => {
    const planned = parseMoney(amount) ?? 0;
    if (many) await call("installments_add", { project: project.id, series: { amount: planned, count: Number(count), first_date: date, budget } });
    else {
      await call("installment_save", {
        project: project.id, installment: { id: installment?.id ?? null, label, due_date: date, planned, paid_before: parseMoney(paid) ?? 0 },
      });
    }
    onClose();
  };
  const remove = async () => {
    await call("installment_delete", { id: installment!.id });
    onClose();
  };
  return (
    <Dialog title={installment ? "Cambiar pago" : "Agregar pagos"} onClose={onClose}>
      <Form submit={save} action="Guardar" onCancel={onClose} extra={installment && <button type="button" className="danger" onClick={remove}><Icon name="trash" />Eliminar</button>}>
        <div className="row">
          <Field label={many ? "Valor de cada cuota" : "Monto"}><MoneyInput value={amount} onChange={setAmount} autoFocus /></Field>
          <Field label={many ? "Fecha de la primera" : "Fecha"}><input type="date" value={date} onChange={(e) => setDate(e.target.value)} /></Field>
          {!installment && <Field label="Cuotas mensuales"><input inputMode="numeric" value={count} onChange={(e) => setCount(e.target.value.replace(/\D/g, "").slice(0, 3))} /></Field>}
        </div>
        {many ? (
          <label className="check"><input type="checkbox" checked={budget} onChange={(e) => setBudget(e.target.checked)} />Apartar la cuota cada mes en el presupuesto</label>
        ) : (
          <div className="row">
            <Field label="Nombre"><input value={label} placeholder="Primer pago" onChange={(e) => setLabel(e.target.value)} /></Field>
            <Field label="Ya pagado (opcional)" hint="Solo lo que no registraste como movimiento."><MoneyInput value={paid} onChange={setPaid} /></Field>
          </div>
        )}
      </Form>
    </Dialog>
  );
}

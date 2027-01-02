import { useState } from "react";
import {
  call, useData, type Category, type Change, type Debt, type Drift, type MonthPlan, type MonthTotal, type Payslip, type PlanLine, type PlanValue, type Side, type Summary,
} from "../lib/api";
import { addMonths, budgetMonth, currentMonth, day, money, moneyInput, monthName, parseMoney, payday, percent, shortMoney, shortMonth, today } from "../lib/format";
import { Bars, Card, Columns, Legend, type BarRow } from "../ui/charts";
import { Assigned, toAssign } from "../ui/Assigned";
import { Inbox } from "../ui/Inbox";
import type { TxDraft } from "../ui/TxForm";
import { Band, Header, Sea } from "../ui/Sea";
import { CategorySelect, Dialog, Field, Form, Meter, MoneyInput, MonthPicker } from "../ui/ui";
import { Conditions } from "./Conditions";
import { Icon } from "../ui/Icon";

const shown = (unit: string, value: number) => (unit === "percent" ? percent(value / 100, 2) : money(value));

export function Budget({ min, register }: { min: string; register: (d: TxDraft) => void }) {
  const [picked, setMonth] = useState<string>();
  const month = picked ?? budgetMonth(today(), min);
  const plan = useData<MonthPlan>("month_plan", { month });
  const s = useData<Summary>("summary", { month });
  const categories = useData<Category[]>("categories");
  const changes = useData<Change[]>("plan_changes");
  const drift = useData<Drift[]>("plan_drift", { month: currentMonth() });
  const [editing, setEditing] = useState<PlanLine>();
  const [adding, setAdding] = useState<Side>();
  const [error, setError] = useState<string>();
  if (!plan || !s || !categories || !changes || !drift) return null;

  const attempt = (work: Promise<unknown>) => work.then(() => setError(undefined), (e) => setError(String(e)));
  const topOf = (l: PlanLine) => {
    const c = categories.find((c) => c.id === l.category_id);
    return c?.parent_id ?? c?.id;
  };
  const row = (l: PlanLine, single = false) => (
    <button key={l.item_id} className="value-row" onClick={() => setEditing(l)}>
      <span>{single ? "Valor mensual" : l.name}</span>
      {l.assigned !== null && l.assigned !== l.amount
        ? <small className="bad">asignaste {money(l.assigned)}</small>
        : <small>{l.auto ? "calculada" : l.one_off ? "solo este mes" : `desde ${shortMonth(l.valid_from)}`}</small>}
      <span className="num">
        {l.unit === "percent" && <span className="muted">{shown("percent", l.value)} </span>}
        {money(l.amount)}
      </span>
    </button>
  );
  const assign = (lines: PlanLine[], on: boolean) => attempt(call("plan_assign", { month, items: lines.map((l) => l.item_id), on }));
  const expenses = toAssign(plan);
  const missing = expenses.filter((l) => l.assigned === null);
  const group = (side: Side) => plan.lines.filter((l) => l.side === side).map((l) => row(l));

  return (
    <>
      <Header>
        <MonthPicker month={month} onChange={setMonth} min={min} />
      </Header>
      <Sea title={plan.free < 0 ? `Lo planeado para ${monthName(month).split(" ")[0]} se pasa por` : `Sin asignar en ${monthName(month).split(" ")[0]}`} value={money(Math.abs(plan.free))}
        note={plan.net > 0 && `Entran ${money(plan.net)} netos y planeaste gastar ${money(plan.expenses)}.`}>
        <Band label="Reparto del ingreso neto" parts={[
          { key: "ready", name: "Ya apartado", value: expenses.reduce((sum, l) => sum + (l.assigned ?? 0), 0), tone: "sun" },
          { key: "missing", name: "Por apartar", value: missing.reduce((sum, l) => sum + l.amount, 0), tone: "bar" },
          { key: "card", name: "Con tarjeta", value: plan.lines.filter((l) => l.side === "expense" && l.card).reduce((sum, l) => sum + l.amount, 0), tone: "due" },
          { key: "free", name: "Sin asignar", value: plan.free, tone: "deep" },
        ]} />
      </Sea>
      {error && <p className="error" role="alert">{error}</p>}
      {drift.map((d) => (
        <p className="notice" key={d.item_id}>
          <span>{d.name} lleva tres meses lejos de {money(d.current)}. El promedio real es {money(d.suggested)}.</span>
          <button onClick={() => attempt(call("plan_apply", {
            changes: [{ op: "set_value", item_id: d.item_id, value: d.suggested, from: currentMonth(), only_month: false }],
          }))}><Icon name="check" />Usar {money(d.suggested)}</button>
        </p>
      ))}

      <div className="board budget">
        <div className="col">
          <Inbox />
          <Payroll month={month} expenses={plan.expenses} attempt={attempt} />
          <Cascade plan={plan} s={s} />
          <Months month={month} />
        </div>
        <div className="col">
          <Card title="Gastos" action={<button onClick={() => setAdding("expense")}><Icon name="plus" />Agregar gasto</button>}
            note={`Marca cada casilla cuando apartes en tu banco la plata de ${monthName(month).split(" ")[0]}. Sale de la nómina anterior, que suele llegar el ${day(payday(addMonths(month, -1)))}.`}>
            <Assigned plan={plan} />
            {missing.length > 0 && missing.length < expenses.length && (
              <p className="note">Falta apartar {money(missing.reduce((sum, l) => sum + l.amount, 0))}.</p>
            )}
            {s.categories.map((c) => {
              const lines = expenses.filter((l) => topOf(l) === c.category_id);
              const ready = lines.filter((l) => l.assigned !== null).length;
              return (
              <div className="budget-group" key={c.category_id}>
                <div className="line">
                  <label className="check">
                    {lines.length > 0 && (
                      <input type="checkbox" className="round" checked={ready === lines.length} aria-label={`${c.name}: asignado`}
                        ref={(el) => { if (el) el.indeterminate = ready > 0 && ready < lines.length; }}
                        onChange={() => assign(lines, ready < lines.length)} />
                    )}
                    <b>{c.name}</b>
                  </label>
                  <span className="num">{money(c.spent)} <span className="muted">{c.budget ? `de ${money(c.budget)}` : "sin presupuesto"}</span></span>
                  <Meter full={c.fixed} value={c.spent} max={c.budget} label={c.pct === null ? "Sin presupuesto" : percent(c.pct)} />
                </div>
                {plan.lines.filter((l) => l.side === "expense" && topOf(l) === c.category_id).map((l) => (
                  <div className="condition" key={l.item_id}>
                    {lines.length > 1 && l.amount > 0 && (
                      <input type="checkbox" className="round" checked={l.assigned !== null} aria-label={`${l.name}: asignado`}
                        onChange={(e) => assign([l], e.target.checked)} />
                    )}
                    {row(l, l.name === c.name)}
                  </div>
                ))}
                <OnCard lines={plan.lines.filter((l) => topOf(l) === c.category_id)} register={register} />
              </div>
              );
            })}
          </Card>
        </div>
        <div className="col">
          <Card title="Ingresos" action={<button onClick={() => setAdding("income")}><Icon name="plus" />Agregar ingreso</button>}>{group("income")}</Card>
          <Card title="Descuentos de nómina" action={<button onClick={() => setAdding("deduction")}><Icon name="plus" />Agregar descuento</button>}>{group("deduction")}</Card>
          <Conditions categories={categories} />
          {changes.length > 0 && (
            <Card title="Cambios recientes">
              {changes.slice(0, 8).map((c) => (
                <div className="change" key={c.id}>
                  <span className={c.status === "undone" ? "undone" : ""}>{c.summary}{c.origin === "mcp" && <small>Desde Claude</small>}</span>
                  {c.status === "applied"
                    ? <button onClick={() => attempt(call("plan_undo", { id: c.id }))} aria-label={`Deshacer: ${c.summary}`}><Icon name="undo" />Deshacer</button>
                    : <small>Deshecho</small>}
                </div>
              ))}
            </Card>
          )}
        </div>
      </div>

      {editing && <ValueDialog line={editing} month={month} onClose={() => setEditing(undefined)} />}
      {adding && <AddDialog side={adding} month={month} categories={categories} onClose={() => setAdding(undefined)} />}
    </>
  );
}

/** Lo que cobra una tarjeta no lleva casilla: esa plata sale de la nómina cuando se liquida la tarjeta. */
function OnCard({ lines, register }: { lines: PlanLine[]; register: (d: TxDraft) => void }) {
  const debts = useData<Debt[]>("debts");
  return [...new Set(lines.flatMap((l) => l.card ?? []))].map((card) => {
    const debt = debts?.find((d) => d.name === card);
    return (
      <p className="on-card" key={card}>
        <span>Se cobra a la tarjeta {card} y la liquidas con la nómina, por eso no se aparta.{debt && debt.balance > 0 && ` Hoy debes ${money(debt.balance)}.`}</span>
        {debt && debt.balance > 0 && (
          <button onClick={() => register({ kind: "transfer", amount: debt.balance, counter_account_id: debt.account_id })}><Icon name="pay" />Registrar pago</button>
        )}
      </p>
    );
  });
}

/** El desprendible que paga este mes, contra lo que se había estimado. */
function Payroll({ month, expenses, attempt }: { month: string; expenses: number; attempt: (work: Promise<unknown>) => void }) {
  const slip = useData<Payslip | null>("payslip", { month });
  if (!slip) return null;
  const short = (m: string) => monthName(m).split(" ")[0];
  const gap = slip.net - slip.planned;
  const over = expenses - slip.net;
  const { outdated } = slip;
  const items = (title: string, list: Payslip["earnings"]) => (
    <>
      <h3>{title}</h3>
      {list.map((i) => <div className="change" key={i.concept}><span>{i.concept}</span><span className="num">{money(i.amount)}</span></div>)}
    </>
  );
  return (
    <Card title={`Nómina de ${short(slip.period)}`} note={`Paga el presupuesto de ${short(month)}.`}>
      <p>{gap === 0
        ? `El desprendible dice ${money(slip.net)}, lo mismo que se había estimado.`
        : `El desprendible dice ${money(slip.net)}: ${money(Math.abs(gap))} ${gap < 0 ? "menos" : "más"} de lo estimado.`}</p>
      {over > 0 && <p className="error">Lo planeado para {short(month)} se pasa por {money(over)}.</p>}
      {outdated && (
        <p className="notice">
          <span>Tu salario básico es {money(slip.base)} y el presupuesto usa {money(outdated.value)}.</span>
          <button onClick={() => attempt(call("plan_apply", {
            changes: [{ op: "set_value", item_id: outdated.item_id, value: slip.base, from: month, only_month: false }],
          }))}><Icon name="edit" />Actualizar</button>
        </p>
      )}
      <details>
        <summary>Ver el desglose</summary>
        {items("Ingresos", slip.earnings)}
        {items("Deducciones", slip.deductions)}
      </details>
    </Card>
  );
}

/** Del salario bruto a lo libre: cada barra empieza donde termina la siguiente. */
function Cascade({ plan, s }: { plan: MonthPlan; s: Summary }) {
  if (!plan.gross) return null;
  let left = plan.gross;
  const take = (key: string, name: string, value: number): BarRow => {
    left -= value;
    return { key, name, value, start: Math.max(0, left), tone: "soft", text: `-${shortMoney(value)}` };
  };
  const rows: BarRow[] = [
    { key: "gross", name: "Ingreso bruto", value: plan.gross },
    ...plan.lines.filter((l) => l.side === "deduction" && l.amount > 0).map((l) => take(`d${l.item_id}`, l.name, l.amount)),
    { key: "net", name: "Ingreso neto", value: plan.net },
    ...s.categories.filter((c) => c.budget > 0).map((c) => take(`c${c.category_id}`, c.name, c.budget)),
    { key: "free", name: plan.free < 0 ? "Se pasa por" : "Libre", value: Math.abs(plan.free), tone: "good" },
  ];
  const big = s.categories.reduce((a, c) => (c.budget > a.budget ? c : a), s.categories[0]);
  return (
    <Card title="Del salario a lo que queda libre" note={plan.net > 0 && big
      ? `${plan.free < 0 ? `Lo planeado se pasa por ${money(-plan.free)}.` : `${s.income_estimated ? "Quedan" : "Con la nómina estimada quedaban"} libres ${money(plan.free)}, el ${percent((plan.free / plan.net) * 100)} del neto.`} Lo que más pesa es ${big.name}: ${percent((big.budget / plan.net) * 100)}.`
      : undefined}>
      <Bars rows={rows} max={plan.gross} />
    </Card>
  );
}

/** Cada mes registrado: lo que entró contra lo que salió. Con un solo mes no hay nada que comparar. */
function Months({ month }: { month: string }) {
  const now = currentMonth();
  const months = useData<MonthTotal[]>("trend", { to: month > now ? month : now })?.filter((m) => m.income || m.spent);
  if (!months || months.length < 2) return null;
  const short = months.filter((m) => m.spent > m.income).length;
  return (
    <Card title="Ingreso y gasto por mes" note={short ? `En ${short} de ${months.length} meses salió más de lo que entró.` : "En ningún mes salió más de lo que entró."}>
      <Legend items={[{ name: "Ingreso", color: "var(--chart-1)" }, { name: "Gasto", color: "var(--chart-2)" }]} />
      <Columns names={["Ingreso", "Gasto"]} label="Ingreso y gasto por mes" columns={months.map((m) => ({
        key: m.month, label: shortMonth(m.month).split(" ")[0], tip: monthName(m.month), value: m.income, compare: m.spent,
      }))} />
    </Card>
  );
}

function ValueDialog({ line, month, onClose }: { line: PlanLine; month: string; onClose: () => void }) {
  const history = useData<PlanValue[]>("plan_history", { itemId: line.item_id });
  const isPercent = line.unit === "percent";
  const [text, setText] = useState(isPercent ? String(line.value / 100).replace(".", ",") : moneyInput(line.value));
  const [from, setFrom] = useState(month);
  const [only, setOnly] = useState(line.one_off);
  const [ending, setEnding] = useState(false);

  const save = async () => {
    const value = isPercent ? Math.round(Number(text.replace(",", ".")) * 100) : parseMoney(text);
    if (value === null || Number.isNaN(value) || !text.trim()) throw new Error("Escribe un valor");
    if (!from) throw new Error("Elige desde qué mes rige");
    await call("plan_apply", { changes: [{ op: "set_value", item_id: line.item_id, value, from, only_month: only }] });
    onClose();
  };
  const end = async () => {
    if (!ending) return setEnding(true);
    await call("plan_apply", { changes: [{ op: "end_item", item_id: line.item_id, last: addMonths(month, -1) }] });
    onClose();
  };
  return (
    <Dialog title={line.name} onClose={onClose}>
      <Form submit={save} action="Guardar" onCancel={onClose} extra={
        <button type="button" className="danger" onClick={end}>
          <Icon name="trash" />{ending ? `Confirmar: quitar desde ${monthName(month)}` : "Quitar"}
        </button>
      }>
        <div className="row">
          <Field label={isPercent ? "Porcentaje del salario" : "Valor mensual"}>
            {isPercent
              ? <input inputMode="decimal" value={text} onChange={(e) => setText(e.target.value)} autoFocus />
              : <MoneyInput value={text} onChange={setText} autoFocus />}
          </Field>
          <Field label={only ? "Mes" : "Rige desde"}><MonthInput value={from} onChange={setFrom} /></Field>
        </div>
        <label className="check"><input type="checkbox" checked={only} onChange={(e) => setOnly(e.target.checked)} />Solo ese mes</label>
        {line.auto && <p className="note">Se calcula con tu salario, tus aportes y la tabla de 2027 (Ley 2646 de 2026). Si guardas un valor, reemplaza al calculado.</p>}
        {history && history.length > 1 && (
          <div className="history">
            <h3>Historial</h3>
            {history.map((h) => (
              <div key={`${h.valid_from}${h.one_off}`}>
                <span>{h.one_off ? "Solo " : "Desde "}{monthName(h.valid_from.slice(0, 7))}</span>
                <span className="num">{h.auto ? "Calculada" : shown(line.unit, h.value)}</span>
              </div>
            ))}
          </div>
        )}
      </Form>
    </Dialog>
  );
}

function AddDialog({ side, month, categories, onClose }: { side: Side; month: string; categories: Category[]; onClose: () => void }) {
  const [name, setName] = useState("");
  const [text, setText] = useState("");
  const [parent, setParent] = useState<number | null>(null);
  const [from, setFrom] = useState(month);
  const save = async () => {
    const value = parseMoney(text);
    if (value === null) throw new Error("Escribe un valor");
    await call("plan_apply", { changes: [{ op: "add_item", name, side, parent_id: parent, value, from }] });
    onClose();
  };
  const title = { expense: "Agregar gasto", income: "Agregar ingreso", deduction: "Agregar descuento" }[side];
  return (
    <Dialog title={title} onClose={onClose}>
      <Form submit={save} action="Agregar" onCancel={onClose}>
        <Field label="Nombre"><input value={name} onChange={(e) => setName(e.target.value)} autoFocus /></Field>
        <div className="row">
          <Field label="Valor mensual"><MoneyInput value={text} onChange={setText} /></Field>
          <Field label="Rige desde"><MonthInput value={from} onChange={setFrom} /></Field>
        </div>
        {side === "expense" && (
          <Field label="Dentro de">
            <CategorySelect categories={categories} value={parent} onChange={setParent} topOnly empty="Una categoría propia" />
          </Field>
        )}
      </Form>
    </Dialog>
  );
}

/** WebKit no dibuja `<input type="month">`, así que se elige de una lista. */
function MonthInput({ value, onChange }: { value: string; onChange: (m: string) => void }) {
  const start = value < currentMonth() ? value : currentMonth();
  const [first] = useState(addMonths(start, -3));
  return (
    <select value={value} onChange={(e) => onChange(e.target.value)}>
      {Array.from({ length: 28 }, (_, n) => addMonths(first, n)).map((m) => <option key={m} value={m}>{monthName(m)}</option>)}
    </select>
  );
}

import { useData, type Debt, type MonthPlan } from "../lib/api";
import { addMonths, budgetMonth, currentMonth, money, monthName, payday, today } from "../lib/format";
import { Meter } from "./ui";
import { Icon } from "./Icon";

/** Lo que se aparta en el banco. Lo que cobra una tarjeta se liquida con la nómina y no se aparta. */
export const toAssign = (plan: MonthPlan) => plan.lines.filter((l) => l.side === "expense" && l.amount > 0 && !l.card);

/** Cuánto de lo presupuestado ya está apartado en el banco. */
export function Assigned({ plan }: { plan: MonthPlan }) {
  const lines = toAssign(plan);
  const total = lines.reduce((sum, l) => sum + l.amount, 0);
  const done = lines.reduce((sum, l) => sum + (l.assigned ?? 0), 0);
  if (!total) return null;
  return (
    <div className="line assigned">
      <span>Asignado para {monthName(plan.month).split(" ")[0]}</span>
      <span className="num">{money(done)} <span className="muted">de {money(total)}</span></span>
      <Meter full value={done} max={total} label={`${money(done)} asignados de ${money(total)}`} />
    </div>
  );
}

/** Desde la nómina y hasta que empieza el mes: recuerda apartar la plata del mes que viene. */
export function AssignNotice({ start, go }: { start: string; go: () => void }) {
  const next = addMonths(currentMonth(), 1);
  const plan = useData<MonthPlan>("month_plan", { month: next });
  const debts = useData<Debt[]>("debts");
  const missing = plan ? toAssign(plan).filter((l) => l.assigned === null) : [];
  const cards = new Set(plan?.lines.map((l) => l.card));
  const owed = debts?.filter((d) => cards.has(d.name) && d.balance > 0) ?? [];
  if (today() < payday(currentMonth()) || budgetMonth(today(), start) !== next || !missing.length) return null;
  const name = monthName(next).split(" ")[0];
  return (
    <p className="notice">
      <span>Con esta nómina se aparta {name}. Faltan {money(missing.reduce((sum, l) => sum + l.amount, 0))} por asignar.
        {owed.map((d) => ` También liquidas la tarjeta ${d.name}: debes ${money(d.balance)}.`)}</span>
      <button onClick={go}><Icon name="check" />Asignar {name}</button>
    </p>
  );
}

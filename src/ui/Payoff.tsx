import { useState, type ReactNode } from "react";
import type { Debt } from "../lib/api";
import { addMonths, currentMonth, money, monthName, parseMoney, shortMonth } from "../lib/format";
import { loanPlan, paymentFor, type Extra, type LoanPlan } from "../lib/loan";
import { Card } from "./charts";
import { Sea } from "./Sea";
import { Field, MoneyInput } from "./ui";
import { Icon } from "./Icon";

export const canSimulate = (d: Debt) => d.balance > 0 && Boolean(d.installment) && d.rate_ea !== null;
const plural = (n: number) => `${n} ${n === 1 ? "mes" : "meses"}`;

/** Qué pasa si abona más: cuándo sale y cuánto deja de pagar en intereses. */
export function Payoff({ debt, children }: { debt: Debt; children: ReactNode }) {
  const now = currentMonth();
  const [extra, setExtra] = useState(0);
  const [once, setOnce] = useState("");
  const [onceAt, setOnceAt] = useState(1);
  const [yearly, setYearly] = useState("");
  const [yearlyAt, setYearlyAt] = useState(1);
  const [goal, setGoal] = useState("");
  const toDebt = debt.installment! - debt.charges;
  const [single, prima] = [parseMoney(once) ?? 0, parseMoney(yearly) ?? 0];
  const more: Extra = { monthly: extra, once: { amount: single, at: onceAt }, yearly: { amount: prima, at: yearlyAt } };
  const simulating = extra > 0 || single > 0 || prima > 0;
  const base = loanPlan(debt.balance, toDebt, debt.rate_ea!);
  const plan = loanPlan(debt.balance, toDebt, debt.rate_ea!, more);
  // Hasta el doble de la cuota, en pasos de $50.000.
  const step = 5_000_000;
  const most = Math.max(step, Math.ceil(debt.installment! / step) * step);
  const months = Math.max(base?.balances.length ?? 0, plan?.balances.length ?? 0) - 1;
  const end = plan && monthName(addMonths(now, plan.balances.length - 1));
  const sooner = base && plan ? base.balances.length - plan.balances.length : 0;
  const gain = !plan ? "La cuota no cubre los intereses: el saldo crece cada mes. Sube el abono para ver cuándo terminarías."
    : !simulating ? "Mueve los abonos para ver cuánto antes sales."
      : !base ? `Con los abonos sí terminas, y pagas ${money(Math.round(plan.interest))} en intereses.`
        : `${sooner ? `${plural(sooner)} antes` : "El mismo mes"}, y te ahorras ${money(Math.round(base.interest - plan.interest))} en intereses.`;
  const clear = () => { setExtra(0); setOnce(""); setYearly(""); };
  const column = (p: LoanPlan | null) => (p ? [shortMonth(addMonths(now, p.balances.length - 1)), String(p.balances.length - 1), money(Math.round(p.interest))] : ["No termina", "", ""]);
  const [without, withExtra] = [column(base), column(plan)];
  const target = Number(goal);
  const needed = target > 0 ? paymentFor(debt.balance, debt.rate_ea!, target) - toDebt : 0;
  const nextMonths = Array.from({ length: 12 }, (_, n) => n + 1);
  const when = (value: number, onChange: (n: number) => void, label: string, text: (m: string) => string, count = nextMonths) => (
    <Field label={label}>
      <select value={value} onChange={(e) => onChange(Number(e.target.value))}>
        {count.map((n) => <option key={n} value={n}>{text(addMonths(now, n))}</option>)}
      </select>
    </Field>
  );
  return (
    <>
      <Sea title={plan ? `Terminas de pagar ${debt.name} en` : `Así no terminas de pagar ${debt.name}`} value={plan ? end : money(debt.balance)}
        side={<p className="aside gain" aria-live="polite">{gain}</p>}>
        {months > 0 && <Balances base={base} plan={plan} top={debt.balance} months={months} label={`Saldo mes a mes. ${gain}`} />}
        {months > 0 && (
          <p className="ends"><span>{monthName(now)}</span>{simulating && base && <span>Línea punteada: sin abonos</span>}<span>{monthName(addMonths(now, months))}</span></p>
        )}
      </Sea>
      <div className="board payoff">
        <div className="col">
          <Card title="Simular abonos" action={simulating && <button onClick={clear}><Icon name="close" />Quitar abonos</button>}>
            <label className="slider">
              <span>Abono extra cada mes</span><b className="num">{money(extra)}</b>
              <input type="range" min={0} max={Math.max(most, extra)} step={step} value={extra} onChange={(e) => setExtra(Number(e.target.value))} />
            </label>
            <div className="fields">
              <div className="row">
                <Field label="Un solo abono"><MoneyInput value={once} onChange={setOnce} /></Field>
                {when(onceAt, setOnceAt, "En", monthName, Array.from({ length: Math.min(60, Math.max(12, months)) }, (_, n) => n + 1))}
              </div>
              <div className="row">
                <Field label="Uno cada año, como una prima"><MoneyInput value={yearly} onChange={setYearly} /></Field>
                {when(yearlyAt, setYearlyAt, "Cada", (m) => monthName(m).split(" ")[0])}
              </div>
              <Field label="Quiero terminar en (meses)">
                <input inputMode="numeric" value={goal} placeholder={base ? String(base.balances.length - 1) : ""} onChange={(e) => setGoal(e.target.value.replace(/\D/g, "").slice(0, 3))} />
              </Field>
            </div>
            {target > 0 && (needed > 0
              ? <div className="change"><span>Necesitas abonar {money(needed)} más cada mes.</span><button onClick={() => setExtra(Math.ceil(needed / step) * step)}>Simular con {money(Math.ceil(needed / step) * step)}</button></div>
              : <p>Con tu cuota actual ya terminas en ese plazo o antes.</p>)}
          </Card>
        </div>
        <div className="col">
          <Card title="Comparación">
            <table>
              <thead><tr><th /><th scope="col">Sin abonos</th><th scope="col">Con abonos</th></tr></thead>
              <tbody>
                {["Termina", "Cuotas que faltan", "Intereses"].map((name, n) => (
                  <tr key={name}><th scope="row">{name}</th><td>{without[n]}</td><td><b>{withExtra[n]}</b></td></tr>
                ))}
              </tbody>
            </table>
            <p className="note">{debt.charges > 0
              ? `De cada cuota, ${money(debt.charges)} van a seguro y otros cargos y no bajan la deuda.${debt.charges_estimated ? " Es un estimado por las cuotas que faltan: pon el valor de tu plan de pagos en «Actualizar»." : ""}`
              : "Es un estimado con la tasa actual y sin seguros."} Cuenta con que cada abono reduce el plazo y no la cuota: pídelo así al banco. Aquí solo simulas: no cambia tu presupuesto.</p>
          </Card>
        </div>
        <div className="col">{children}</div>
      </div>
    </>
  );
}

/** El saldo de cada mes. La silueta punteada es lo que se debería sin abonos. */
function Balances({ base, plan, top, months, label }: { base: LoanPlan | null; plan: LoanPlan | null; top: number; months: number; label: string }) {
  // En créditos largos cada barra agrupa varios meses, para que se distingan.
  const every = Math.ceil(months / 72);
  const height = (v = 0) => `${Math.min(100, (v / top) * 100)}%`;
  return (
    <div className="balances" role="img" aria-label={label}>
      {Array.from({ length: Math.ceil(months / every) }, (_, n) => (
        <span key={n}><i className="ghost" style={{ height: height(base?.balances[n * every]) }} /><i style={{ height: height(plan?.balances[n * every]) }} /></span>
      ))}
    </div>
  );
}

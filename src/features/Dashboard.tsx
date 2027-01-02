import { useState } from "react";
import type { Screen } from "../App";
import {
  useData, type Agenda, type Alert, type Category, type Debt, type MonthPlan, type MonthTotal, type Project, type Saving, type Summary, type Tx, type Wealth,
} from "../lib/api";
import { addMonths, currentMonth, day, daysIn, money, monthName, payday, percent, shortDay, shortMoney, shortMonth, today, weekday } from "../lib/format";
import { forecast, type DayAhead } from "../lib/forecast";
import { feeParts, paidPct } from "../lib/goal";
import { Arrange, resetArrange, type Tile } from "../ui/Arrange";
import { DueList } from "../ui/Bills";
import { Bars, Card, Columns, Legend, LineChart, type Series } from "../ui/charts";
import { Assigned, AssignNotice } from "../ui/Assigned";
import type { TxDraft } from "../ui/TxForm";
import { Header, Sea } from "../ui/Sea";
import { Meter, MonthPicker } from "../ui/ui";
import { Icon } from "../ui/Icon";

const LAYOUT = {
  1: [["pace", "cats", "months", "shops", "worth"]],
  2: [["cats", "months"], ["pace", "worth", "shops"]],
  3: [["cats"], ["pace", "worth"], ["months", "shops"]],
};
const NEXT = 6;
const nameOf = (month: string) => monthName(month).split(" ")[0];

export function Dashboard({ month, setMonth, min, go, openDay, register }: {
  month: string; setMonth: (m: string) => void; min: string; go: (s: Screen) => void; openDay: (date: string) => void; register: (d: TxDraft) => void;
}) {
  const s = useData<Summary>("summary", { month });
  const plan = useData<MonthPlan>("month_plan", { month });
  const projects = useData<Project[]>("projects");
  const loose = useData<Saving[]>("loose_savings");
  const debts = useData<Debt[]>("debts");
  const alerts = useData<Alert[]>("alerts", { month });
  const agenda = useData<Agenda>("agenda", { month });
  const txs = useData<Tx[]>("tx_list", { filter: { month } });
  const earlier = useData<Tx[]>("tx_list", { filter: { month: addMonths(month, -1) } });
  const categories = useData<Category[]>("categories");
  const wealth = useData<Wealth[]>("wealth");
  const trend = useData<MonthTotal[]>("trend", { to: currentMonth() > month ? currentMonth() : month });
  const [editing, setEditing] = useState(false);
  const [resets, setResets] = useState(0);
  if (!s || !plan || !projects || !loose || !debts || !alerts || !agenda || !txs || !earlier || !categories || !wealth || !trend) return null;

  if (!plan.lines.length && !s.spent) {
    return (
      <>
        <Sea title={`Libre para gastar en ${nameOf(month)}`} value={money(0)} />
        <section className="empty">
          <h2>Empieza por tu presupuesto</h2>
          <p>Escribe tu ingreso y tus gastos de cada mes: con eso ya sabrás cuánto te queda disponible. Después puedes agregar deudas, pagos con fecha y proyectos, y conectar tu correo en Ajustes.</p>
          <button className="primary" onClick={() => go("Presupuesto")}><Icon name="edit" />Armar presupuesto</button>
        </section>
      </>
    );
  }

  const waiting = currentMonth() < min;
  const name = nameOf(month);
  const undated = s.commitments.filter((c) => !c.due_date);
  const later = agenda.next.length - NEXT;
  const tiles: Record<string, Tile> = {
    pace: { name: "Ritmo de gasto", fills: true, content: <Pace s={s} txs={txs} earlier={earlier} month={month} min={min} /> },
    cats: { name: "Gasto y presupuesto", content: (
      <Card title="Gasto y presupuesto" action={<button onClick={() => go("Presupuesto")}><Icon name="edit" />Ajustar</button>}>
        {s.categories.map((c) => (
          <div className="line" key={c.category_id}>
            <span>{c.name}</span>
            <span className="num">
              {money(c.spent)} <span className="muted">{c.budget ? `de ${money(c.budget)}` : "sin presupuesto"}</span>
            </span>
            <Meter full={c.fixed} value={c.spent} max={c.budget} label={c.pct === null ? "Sin presupuesto" : percent(c.pct)} />
          </div>
        ))}
        <Assigned plan={plan} />
        {s.uncategorized !== 0 && (
          <button className="line link" onClick={() => go("Movimientos")}>
            <span>Sin categoría</span><span className="num">{money(s.uncategorized)}</span>
          </button>
        )}
      </Card>
    ) },
    worth: { name: "Patrimonio y deudas", content: <Worth history={wealth} /> },
    months: { name: "Meses en que más gastas", fills: true, content: <Months trend={trend} month={month} min={min} /> },
    shops: { name: "Comercios", content: <Shops txs={txs} categories={categories} name={name} /> },
  };
  return (
    <>
      <Header><MonthPicker month={month} onChange={setMonth} min={min} /></Header>
      <MonthSea key={month} s={s} days={forecast(s, txs, today())} openDay={openDay} />
      {(waiting || alerts.length > 0) && (
        <ul className="alerts">
          {waiting && <li>El registro empieza el {day(`${min}-01`)}. Por ahora ves lo planeado; los proyectos y las deudas ya están al día.</li>}
          {alerts.map((a) => <li key={`${a.condition_id}${a.subject}`}>{a.text}</li>)}
        </ul>
      )}
      <AssignNotice start={min} go={() => go("Presupuesto")} />
      <div className="board overview">
        <div className="col">
          <Card title="Próximos pagos" action={<small>Faltan {money(s.committed)}</small>}>
            {agenda.next.length === 0 && <p className="muted">No queda nada por pagar hasta el fin del mes siguiente.</p>}
            <DueList dues={agenda.next.slice(0, NEXT)} register={register} compact />
            {later > 0 && <p className="note">Después, {later} {later === 1 ? "pago" : "pagos"} más hasta el fin del mes siguiente.</p>}
            {undated.length > 0 && (
              <p className="note">Gastos fijos sin fecha: {undated.map((c) => `${c.name} ${money(c.amount)}`).join(", ")}.</p>
            )}
          </Card>
        </div>
        <div className="col"><Split s={s} name={name} /></div>
        <div className="col"><Dates month={month} income={s.income} projects={projects} savings={[...projects.flatMap((p) => p.savings), ...loose]} /></div>
        <div className="col"><Money now={wealth.at(-1)} projects={projects} debts={debts} go={go} /></div>
      </div>
      <div className="section-head more-head">
        <h2>En qué se va tu plata</h2>
        <span>
          {editing && <button onClick={() => { resetArrange("resumen"); setResets(resets + 1); }}><Icon name="undo" />Restablecer</button>}
          <button aria-pressed={editing} onClick={() => setEditing(!editing)}><Icon name={editing ? "check" : "move"} />{editing ? "Listo" : "Reacomodar"}</button>
        </span>
      </div>
      <Arrange key={resets} tiles={tiles} defaults={LAYOUT} storage="resumen" editing={editing} />
    </>
  );
}

/** Lo que queda del ingreso cada día. Tocar un día dice qué sale. */
function MonthSea({ s, days, openDay }: { s: Summary; days: DayAhead[]; openDay: (date: string) => void }) {
  const now = today();
  const name = nameOf(s.month);
  const [picked, setPicked] = useState(now.slice(0, 7) === s.month ? Number(now.slice(8)) : 1);
  const d = days[picked - 1];
  const pay = payday(s.month);
  const top = Math.max(1, s.income, ...days.map((x) => Math.max(0, x.left) + x.out + (x.date >= pay ? s.income : 0)));
  const height = (v: number) => `${(Math.max(0, v) / top) * 100}%`;
  // Solo llevan nombre los días que más pesan, y sin que un texto pise al siguiente.
  let free = 0;
  const heavy = [...days].filter((x) => x.out).sort((a, b) => b.out - a.out).slice(0, 3).map((x) => x.n);
  const labels = days.map((x) => {
    const text = x.date === pay ? "Nómina" : heavy.includes(x.n) ? x.names.slice(0, 2).join(" y ") : "";
    if (!text || x.n < free || x.n === picked || x.n > 28 && x.date !== pay) return "";
    free = x.n + Math.ceil(text.length / 4) + 1;
    return text;
  });
  const move = (to: number) => {
    const n = Math.min(days.length, Math.max(1, to));
    setPicked(n);
    document.getElementById(`queda-${n}`)?.focus();
  };
  return (
    <Sea title={s.available < 0 ? `Te falta para cerrar ${name}` : `Libre para gastar en ${name}`} value={money(Math.abs(s.available))}
      note={s.spent ? `Llevas gastados ${money(s.spent)} y faltan ${money(s.committed)} por pagar.` : undefined}
      side={(
        <div className="aside" aria-live="polite">
          <span>{weekday(d.date)} {day(d.date)}</span>
          <strong>{d.left < 0 ? "Faltan" : "Quedan"} {money(Math.abs(d.left))}</strong>
          <span>{d.names.length ? `${d.date < now ? "Salió" : "Sale"}: ${d.names.slice(0, 3).join(", ")}${d.names.length > 3 ? ` y ${d.names.length - 3} más` : ""}, ${money(d.out)}` : d.date === pay ? "Suele llegar la nómina" : "Sin pagos este día"}</span>
        </div>
      )}>
      <div className="days-ahead" role="group" aria-label={`Lo que queda cada día de ${name}`}
        onKeyDown={(e) => {
          const by = { ArrowLeft: -1, ArrowRight: 1 }[e.key];
          if (by) { e.preventDefault(); move(picked + by); }
        }}>
        {days.map((x, i) => (
          <button key={x.n} id={`queda-${x.n}`} tabIndex={x.n === picked ? 0 : -1} aria-pressed={x.n === picked} aria-label={`${day(x.date)}: quedan ${money(x.left)}`}
            className={x.n === picked ? "glass" : ""} onClick={() => setPicked(x.n)} onDoubleClick={() => openDay(x.date)}>
            <span className="stack">
              {labels[i] && <em>{labels[i]}</em>}
              {x.date >= pay && <i className="coming" style={{ height: height(s.income) }} />}
              {x.out > 0 && <i className="out" style={{ height: height(x.out) }} />}
              <i className="left" style={{ height: height(x.left) }} />
            </span>
            <span className="n">{x.n}</span>
          </button>
        ))}
      </div>
    </Sea>
  );
}

const TONES = ["var(--split-2)", "var(--split-3)", "var(--split-4)", "var(--split-5)"];

/** A dónde va el ingreso del mes. */
function Split({ s, name }: { s: Summary; name: string }) {
  const use = (c: { budget: number; spent: number }) => Math.max(c.budget, c.spent);
  const variable = s.categories.filter((c) => !c.fixed && use(c) > 0).sort((a, b) => use(b) - use(a));
  const shown = variable.length > TONES.length ? variable.slice(0, TONES.length - 1) : variable;
  const others = variable.slice(shown.length).reduce((sum, c) => sum + use(c), 0) + Math.max(0, s.uncategorized);
  const rows = [
    { name: "Pagos del mes", value: s.categories.filter((c) => c.fixed).reduce((sum, c) => sum + use(c), 0), color: "var(--split-1)" },
    ...shown.map((c, n) => ({ name: c.name, value: use(c), color: TONES[n] })),
    { name: variable.length > shown.length ? "Lo demás" : "Sin categoría", value: others, color: TONES[TONES.length - 1] },
  ].filter((r) => r.value > 0);
  const rest = s.income - rows.reduce((sum, r) => sum + r.value, 0);
  const all = rest > 0 ? [...rows, { name: "Sin asignar", value: rest, color: "var(--sun)" }] : rows;
  const left = s.categories.filter((c) => !c.fixed).reduce((sum, c) => sum + Math.max(0, c.budget - c.spent), 0);
  const days = s.month > currentMonth() ? daysIn(s.month) : s.month === currentMonth() ? daysIn(s.month) - Number(today().slice(8)) + 1 : 0;
  return (
    <Card title={`Reparto de ${name}`} action={<span className="num">{money(s.income)}</span>}>
      <div className="split" aria-hidden="true">{all.map((r) => <i key={r.name} style={{ flexGrow: r.value, background: r.color }} />)}</div>
      <ul className="rows">
        {all.map((r) => <li key={r.name}><span><i className="key" style={{ background: r.color }} />{r.name}</span><span className="num">{money(r.value)}</span></li>)}
      </ul>
      {rest < 0 && <p className="error">Lo planeado se pasa por {money(-rest)}.</p>}
      {days > 0 && left > 0 && <p className="note">Para gastos variables quedan unos {money(Math.floor(left / days / 10000) * 10000)} diarios.</p>}
    </Card>
  );
}

/** Lo que cambia tu plata más allá de los pagos del mes. */
function Dates({ month, income, projects, savings }: { month: string; income: number; projects: Project[]; savings: Saving[] }) {
  const now = today();
  const end = `${month}-${daysIn(month)}`;
  const items = [
    { date: payday(month), name: "Nómina", amount: income },
    ...projects.flatMap((p) => p.upcoming.filter((u) => u.date > end).slice(0, 2).map((u) => ({ date: u.date, name: `${p.name}: ${u.labels.join(" y ")}`, amount: u.amount }))),
    ...projects.flatMap((p) => (p.closing_date ? [{ date: p.closing_date, name: p.fee ? `Firma de ${p.name}` : p.name, amount: 0 }] : [])),
    ...savings.flatMap((x) => (x.source === "cdt" && x.available_from ? [{ date: x.available_from, name: `Vence ${x.label}`, amount: x.amount }] : [])),
  ].filter((x) => x.date >= now).sort((a, b) => a.date.localeCompare(b.date)).slice(0, NEXT);
  return (
    <Card title="Fechas que vienen">
      {items.length === 0 && <p className="muted">Aquí verás la nómina, los CDT que vencen y las fechas de tus proyectos.</p>}
      <ul className="rows">
        {items.map((x) => <li key={`${x.date}${x.name}`}><time dateTime={x.date}>{shortDay(x.date)}</time><span>{x.name}</span>{x.amount > 0 && <span className="num">{money(x.amount)}</span>}</li>)}
      </ul>
    </Card>
  );
}

function Money({ now, projects, debts, go }: { now?: Wealth; projects: Project[]; debts: Debt[]; go: (s: Screen) => void }) {
  const owed = debts.filter((d) => d.balance > 0);
  return (
    <Card title="Tu plata" action={<button onClick={() => go("Cuentas")}><Icon name="arrow" />Ver cuentas</button>}>
      {!now && <p className="muted">Agrega tus ahorros y tus deudas para verlos juntos.</p>}
      {now && (
        <ul className="rows strong">
          <li><span>Ahorrado</span><span className="num">{money(now.saved)}</span></li>
          {now.paid > 0 && <li><span>Invertido</span><span className="num">{money(now.paid)}</span></li>}
          <li><span>Debes</span><span className={now.debt ? "num bad" : "num"}>{money(now.debt)}</span></li>
        </ul>
      )}
      {projects.slice(0, 3).map((p) => {
        const { fee, missing } = feeParts(p);
        const pct = p.fee && fee ? paidPct(p) : p.target ? p.pct : null;
        return (
          <button className="line link" key={p.id} onClick={() => go("Proyectos")}>
            <b>{p.name}</b><span className="num">{pct === null ? money(p.saved + p.paid) : percent(pct, 1)}</span>
            {pct !== null && <Meter full value={pct} max={100} label={percent(pct, 1)} />}
            {p.fee && missing > 0 && <small className="bad">Faltan {money(missing)}</small>}
          </button>
        );
      })}
      {owed.slice(0, 3).map((d) => (
        <button className="line link" key={d.id} onClick={() => go("Deudas")}>
          <b>{d.name}</b><span className="num">{money(d.balance)}</span>
          <small>{d.payoff ? `Terminas en ${monthName(d.payoff)}` : d.credit_limit ? `${percent((d.balance / d.credit_limit) * 100)} del cupo` : "Sin fecha de salida"}</small>
        </button>
      ))}
    </Card>
  );
}

/** Gasto variable acumulado por día. Lo fijo no depende del ritmo. */
function cumulative(txs: Tx[], fixed: Set<number>, month: string): number[] {
  const days = daysIn(month);
  const byDay = Array<number>(days + 1).fill(0);
  for (const t of txs) {
    if (t.kind !== "expense" || (t.category_id !== null && fixed.has(t.category_id))) continue;
    const d = t.date.slice(0, 7) < month ? 1 : t.date.slice(0, 7) > month ? days : Number(t.date.slice(8));
    byDay[d] += t.amount;
  }
  let sum = 0;
  return byDay.map((v) => (sum += v));
}

/** ¿Voy gastando más rápido de lo que alcanza, y más que el mes pasado? */
function Pace({ s, txs, earlier, month, min }: { s: Summary; txs: Tx[]; earlier: Tx[]; month: string; min: string }) {
  const fixed = new Set(s.categories.filter((c) => c.fixed).flatMap((c) => [c.category_id, ...c.subs.map((x) => x.category_id)]));
  const budget = s.categories.filter((c) => !c.fixed).reduce((sum, c) => sum + c.budget, 0);
  const days = daysIn(month);
  const now = today();
  const last = now.slice(0, 7) < month ? 0 : now.slice(0, 7) > month ? days : Number(now.slice(8));
  const total = cumulative(txs, fixed, month);
  const spent = total[last];
  const ahead = (budget * last) / days - spent;
  // Con menos de cinco días la proyección cambia demasiado con una sola compra.
  const projected = last >= 5 && last < days ? (spent / last) * days : undefined;
  const before = addMonths(month, -1);
  const past = cumulative(earlier, fixed, before).slice(0, days + 1);
  const compare = before >= min && past.at(-1)! > 0;
  const gap = spent - past[Math.min(last, past.length - 1)];
  const series: Series[] = [
    { name: "Ritmo parejo", color: "var(--chart-3)", dashed: true, points: [{ x: 0, y: 0 }, { x: days, y: budget }] },
    ...(compare ? [{ name: `En ${nameOf(before)}`, color: "var(--chart-4)", points: past.map((y, x) => ({ x, y })) }] : []),
    ...(last ? [{ name: compare ? `En ${nameOf(month)}` : "Gastado", color: "var(--chart-1)", area: true, points: total.slice(0, last + 1).map((y, x) => ({ x, y })) }] : []),
    ...(projected !== undefined ? [{ name: "Si sigues así", color: "var(--chart-2)", dashed: true, points: [{ x: last, y: spent }, { x: days, y: projected }] }] : []),
  ];
  const note = !budget ? "Ponles presupuesto a los gastos variables para ver tu ritmo."
    : !last ? `Tienes ${money(budget)} para gastos variables: unos ${money(Math.floor(budget / days / 100) * 100)} por día.`
      : `${ahead >= 0 ? `Vas ${shortMoney(ahead)} por debajo` : `Vas ${shortMoney(-ahead)} por encima`} del ritmo parejo${
        compare ? ` y ${shortMoney(Math.abs(gap))} ${gap < 0 ? "por debajo" : "por encima"} de ${nameOf(before)}${last < days ? " a esta altura" : ""}` : ""}.${
        projected !== undefined ? ` Si sigues así cierras en ${shortMoney(projected)} de ${shortMoney(budget)}.` : ""}`;
  return (
    <Card title="Ritmo de los gastos variables" note={note}>
      <Legend items={series} />
      <LineChart series={series} domain={[0, days]} xTicks={[1, 8, 15, 22, days]} xLabel={String} tipLabel={(x) => `Día ${x}`} label={note}
        mark={last > 0 && last < days ? { x: last, text: "Hoy" } : undefined} />
    </Card>
  );
}

/** Lo que tiene contra lo que debe. La app guarda una foto por mes; con una sola no hay evolución que mostrar. */
function Worth({ history }: { history: Wealth[] }) {
  const now = history.at(-1);
  if (!now) return <Card title="Patrimonio y deudas"><p className="muted">Agrega tus deudas y tus ahorros para compararlos cada mes.</p></Card>;
  const own = (w: Wealth) => w.saved + w.paid;
  const net = own(now) - now.debt;
  const months = history.slice(-12);
  const first = months[0];
  const change = net - (own(first) - first.debt);
  const note = `${net >= 0 ? `Tienes ${money(net)} más de lo que debes.` : `Debes ${money(-net)} más de lo que tienes.`}${
    months.length > 1 ? ` Desde ${nameOf(first.month)} ${change >= 0 ? "mejoraste" : "bajaste"} ${shortMoney(Math.abs(change))}.` : ""}`;
  return (
    <Card title="Patrimonio y deudas" note={note}>
      <div className="versus">
        <div><small>Patrimonio</small><strong>{money(own(now))}</strong></div>
        <div><small>Deudas</small><strong>{money(now.debt)}</strong></div>
      </div>
      {months.length > 1 ? (
        <>
          <Legend items={[{ name: "Patrimonio", color: "var(--chart-1)" }, { name: "Deudas", color: "var(--chart-2)" }]} />
          <Columns names={["Patrimonio", "Deudas"]} label={note} height={170} columns={months.map((w) => ({
            key: w.month, label: shortMonth(w.month).split(" ")[0], tip: monthName(w.month), value: own(w), compare: w.debt,
          }))} />
          <p className="note">Patrimonio: {money(now.saved)} en ahorros y {money(now.paid)} pagados en proyectos.</p>
        </>
      ) : (
        <>
          <Bars rows={[
            { key: "saved", name: "Ahorros", value: now.saved }, { key: "paid", name: "Pagado en proyectos", value: now.paid },
            { key: "debt", name: "Deudas", value: now.debt, tone: "good" },
          ]} />
          <p className="note">Guardo una foto cada mes. En {nameOf(addMonths(now.month, 1))} verás aquí cómo cambia.</p>
        </>
      )}
    </Card>
  );
}

const TOP = 6;

/** Cuánto se gastó en cada mes y en qué. Tocar una columna cambia el desglose. */
function Months({ trend, month, min }: { trend: MonthTotal[]; month: string; min: string }) {
  const [picked, setPicked] = useState<string>();
  const title = "Meses en que más gastas";
  const months = trend.filter((m) => m.spent > 0);
  if (!months.length) {
    return <Card title={title}><p className="muted">Desde {nameOf(min)} verás aquí en qué meses gastas más y en qué.</p></Card>;
  }
  const top = months.reduce((a, m) => (m.spent > a.spent ? m : a));
  const m = months.find((x) => x.month === picked) ?? months.find((x) => x.month === month) ?? top;
  const others = months.filter((x) => x.month !== m.month);
  const usual = (name: string) => others.reduce((sum, x) => sum + (x.categories.find((c) => c.name === name)?.spent ?? 0), 0) / Math.max(1, others.length);
  const jump = m.categories.map((c) => ({ name: c.name, by: c.spent - usual(c.name) })).sort((a, b) => b.by - a.by)[0];
  const rest = m.categories.slice(TOP).reduce((sum, c) => sum + c.spent, 0);
  const note = months.length < 2 ? `En ${nameOf(m.month)} van ${money(m.spent)}. Con dos meses ya se pueden comparar.`
    : `El mes más alto es ${nameOf(top.month)}, con ${money(top.spent)}.${
      jump && jump.by > 0 ? ` En ${nameOf(m.month)} lo que más subió frente a tus otros meses fue ${jump.name}: ${shortMoney(jump.by)} más.` : ""}`;
  return (
    <Card title={title} note={note}>
      {months.length > 1 && (
        <Columns fill names={["Gasto"]} label={note} height={150} picked={m.month} onPick={setPicked} columns={months.map((x) => ({
          key: x.month, label: shortMonth(x.month).split(" ")[0], tip: monthName(x.month), value: x.spent,
        }))} />
      )}
      <label className="breakdown">
        <span>En qué se fue</span>
        <select value={m.month} onChange={(e) => setPicked(e.target.value)}>
          {months.map((x) => <option key={x.month} value={x.month}>{monthName(x.month)}</option>)}
        </select>
      </label>
      <Bars rows={[
        ...m.categories.slice(0, TOP).map((c) => ({ key: c.name, name: c.name, value: c.spent })),
        ...(rest > 0 ? [{ key: "rest", name: "Las demás", value: rest, tone: "soft" as const }] : []),
      ]} />
    </Card>
  );
}

/** A quién se le va más plata en el mes. El arriendo, los créditos y los proyectos no son comercios. */
function Shops({ txs, categories, name }: { txs: Tx[]; categories: Category[]; name: string }) {
  const left = new Set(categories.filter((c) => c.kind !== "expense" || c.name === "Arriendo").map((c) => c.id));
  const sums = new Map<string, number>();
  let total = 0;
  for (const t of txs) {
    if (t.kind !== "expense" || !t.merchant || (t.category_id !== null && left.has(t.category_id))) continue;
    sums.set(t.merchant, (sums.get(t.merchant) ?? 0) + t.amount);
    total += t.amount;
  }
  const rows = [...sums].filter(([, v]) => v > 0).sort((a, b) => b[1] - a[1]);
  const lead = rows.slice(0, 3).reduce((sum, [, v]) => sum + v, 0);
  return (
    <Card title={`Comercios que más te cuestan en ${name}`}
      note={rows.length > 3 ? `Los tres primeros suman ${money(lead)}, el ${percent((lead / total) * 100)} de lo pagado en comercios.` : undefined}>
      {rows.length ? <Bars rows={rows.slice(0, 8).map(([key, value]) => ({ key, name: key, value }))} />
        : <p className="muted">Aquí verás a qué comercios se les va más plata en {name}.</p>}
    </Card>
  );
}

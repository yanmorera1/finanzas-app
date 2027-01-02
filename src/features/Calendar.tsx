import { useState } from "react";
import type { Screen } from "../App";
import { useData, type Account, type Agenda, type Calendar, type CalendarDay, type Due, type Tx } from "../lib/api";
import { addDays, day, money, monthName, shortMoney, today, weekday } from "../lib/format";
import { BalancesDialog } from "./Savings";
import { DueList } from "../ui/Bills";
import { Card, LineChart } from "../ui/charts";
import type { TxDraft } from "../ui/TxForm";
import { TxRow, txName } from "../ui/TxRow";
import { Header, Sea } from "../ui/Sea";
import { MonthPicker } from "../ui/ui";
import { Icon } from "../ui/Icon";

const WEEK = ["lun", "mar", "mié", "jue", "vie", "sáb", "dom"];
const FITS = 3;

/** Todos los movimientos en su día, con el saldo de la cuenta al cierre de cada uno. */
export function CalendarScreen({ date, setDate, open, go }: { go: (s: Screen) => void; date: string; setDate: (d: string) => void; open: (d: TxDraft) => void }) {
  const month = date.slice(0, 7);
  const data = useData<Calendar>("calendar", { month });
  const dues = useData<Agenda>("agenda", { month })?.month;
  const accounts = useData<Account[]>("accounts");
  const [confirming, setConfirming] = useState(false);
  if (!data || !dues || !accounts || data.days[0].date.slice(0, 7) !== month) return null;
  const now = today();
  const shown = data.days.find((d) => d.date === date)!;
  const { balance } = shown;
  const pending = dues.filter((d) => d.status !== "paid");
  const goTo = (m: string) => setDate(m === now.slice(0, 7) ? now : `${m}-01`);
  const move = (by: number) => {
    const to = addDays(date, by);
    setDate(to);
    // El foco sigue al día elegido, también si está en otro mes.
    requestAnimationFrame(() => requestAnimationFrame(() => document.getElementById(`dia-${to}`)?.focus()));
  };
  const offset = (new Date(`${month}-01T12:00:00`).getDay() + 6) % 7;
  return (
    <>
      <Header>
        {date !== now && <button onClick={() => setDate(now)}><Icon name="calendar" />Hoy</button>}
        <MonthPicker month={month} onChange={goTo} />
      </Header>
      <Sea title={`Saldo de ${data.account}`} value={balance === null ? "Sin saldo" : money(balance)} note={balance === null ? undefined : `Al cierre del ${day(shown.date)}.`} />
      <div className="board calendar-board">
        <Card className="month">
          <div className="week" aria-hidden="true">{WEEK.map((d) => <small key={d}>{d}</small>)}</div>
          <div className="days" onKeyDown={(e) => {
            const by = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -7, ArrowDown: 7 }[e.key];
            if (!by) return;
            e.preventDefault();
            move(by);
          }}>
            {data.days.map((d, n) => (
              <DayCell key={d.date} d={d} before={n ? data.days[n - 1].balance : data.opening} txs={data.movements.filter((t) => t.date === d.date)} dues={pending.filter((p) => p.due_date === d.date)}
                column={n ? undefined : offset + 1} now={d.date === now} picked={d.date === date} pick={() => setDate(d.date)} />
            ))}
          </div>
        </Card>
        <div className="col">
          <DayDetail data={data} date={date} accounts={accounts} dues={pending.filter((p) => p.due_date === date)} open={open} />
          <Balance data={data} month={month} confirm={() => setConfirming(true)} go={() => go("Cuentas")} />
        </div>
      </div>
      {confirming && <BalancesDialog onClose={() => setConfirming(false)} />}
    </>
  );
}

/** El monto en la celda, sin el signo de pesos para que quepa el nombre. */
const brief = (cents: number) => shortMoney(Math.abs(cents)).replace("$", "");
const sign = (t: Tx) => (t.kind === "transfer" ? "" : t.kind === "income" || t.amount < 0 ? "+" : "-");
const tone = (t: Tx) => (t.kind === "transfer" ? "moved" : t.kind === "income" || t.amount < 0 ? "in" : "out");

function DayCell({ d, before, txs, dues, column, now, picked, pick }: {
  d: CalendarDay; before: number | null; txs: Tx[]; dues: Due[]; column?: number; now: boolean; picked: boolean; pick: () => void;
}) {
  const items = [
    ...(d.cdt ? [{ key: "cdt", tone: d.date > today() ? "unpaid" : d.cdt > 0 ? "in" : "moved", name: d.cdt > 0 ? "Vence CDT" : "Abres CDT", amount: brief(d.cdt) }] : []),
    ...txs.map((t) => ({ key: `t${t.id}`, tone: tone(t), name: txName(t), amount: `${sign(t)}${brief(t.amount)}` })),
    ...dues.map((p) => ({ key: `d${p.bill_id}${p.name}`, tone: "unpaid", name: p.name, amount: p.amount === null ? "" : brief(p.amount) })),
  ];
  const shown = items.length > FITS ? FITS - 1 : FITS;
  const label = [
    day(d.date), d.income && `entró ${money(d.income)}`, d.spent && `salió ${money(d.spent)}`,
    dues.length && `por pagar: ${dues.map((p) => p.name).join(", ")}`, d.balance !== null && `saldo ${money(d.balance)}`,
  ].filter(Boolean).join(", ");
  return (
    <button id={`dia-${d.date}`} className={`day-cell${picked ? " picked" : ""}${now ? " now" : ""}${d.date > today() ? " future" : ""}`} style={column ? { gridColumnStart: column } : undefined}
      tabIndex={picked ? 0 : -1} aria-pressed={picked} aria-label={label} onClick={pick}>
      <b>{Number(d.date.slice(8))}</b>
      {items.slice(0, shown).map((i) => <span key={i.key} className={`chip-tx ${i.tone}`}><i>{i.name}</i><em>{i.amount}</em></span>)}
      {items.length > shown && <span className="more">{items.length - shown} más</span>}
      {d.balance !== null && <small className={`num${d.balance < 0 ? " bad" : d.balance !== (before ?? 0) + d.yields ? " changed" : ""}`}>{money(d.balance)}</small>}
    </button>
  );
}

function DayDetail({ data, date, accounts, dues, open }: {
  data: Calendar; date: string; accounts: Account[]; dues: Due[]; open: (d: TxDraft) => void;
}) {
  const n = data.days.findIndex((d) => d.date === date);
  const { balance, adjustment, yields, cdt } = data.days[n];
  const before = n ? data.days[n - 1].balance : data.opening;
  const txs = data.movements.filter((t) => t.date === date);
  const onCard = txs.some((t) => t.kind === "expense" && accounts.find((a) => a.id === t.account_id)?.type === "credit_card");
  return (
    <Card title={`${weekday(date)} ${day(date)}`} className="day-detail" action={<button onClick={() => open({ date })}><Icon name="plus" />Agregar</button>}>
      {balance !== null && before !== null && (
        <p className="from-to">
          <span><small>Empezó en</small><b className="num">{money(before)}</b></span>
          <span><small>Terminó en</small><b className="num">{money(balance)}</b></span>
        </p>
      )}
      {yields > 0 && <p className="note">Las cajitas rindieron cerca de {money(yields)} este día.</p>}
      {cdt !== 0 && <p>{cdt > 0 ? `Vence un CDT y ${money(cdt)} vuelven a su cajita.` : `Pasas ${money(-cdt)} de una cajita a un CDT.`}</p>}
      {adjustment !== 0 && <p className="note">El saldo que confirmaste es {money(Math.abs(adjustment))} {adjustment < 0 ? "menor" : "mayor"} que el calculado: puede faltar un movimiento.</p>}
      {txs.map((t) => <TxRow key={t.id} t={t} edit={open} />)}
      {txs.length === 0 && dues.length === 0 && cdt === 0 && <p className="muted">Sin movimientos.</p>}
      {onCard && <p className="note">Lo pagado con tarjeta baja el saldo el día que pagas la tarjeta.</p>}
      {dues.length > 0 && <><h3>Por pagar</h3><DueList dues={dues} register={open} hints /></>}
    </Card>
  );
}

function Balance({ data, month, confirm, go }: { data: Calendar; month: string; confirm: () => void; go: () => void }) {
  const income = data.days.reduce((sum, d) => sum + d.income, 0);
  const spent = data.days.reduce((sum, d) => sum + d.spent, 0);
  const known = data.days.flatMap((d, n) => (d.balance === null ? [] : [{ x: n + 1, y: d.balance }]));
  const points = data.opening !== null && known[0]?.x === 1 ? [{ x: 0, y: data.opening }, ...known] : known;
  const last = known.at(-1);
  const low = known.reduce((a, p) => (p.y < a.y ? p : a), known[0]);
  const note = last && low && `${last.y === low.y ? "Está en su punto más bajo del mes" : `El punto más bajo fue el ${day(`${month}-${String(low.x).padStart(2, "0")}`)}, con ${money(low.y)}`}.`;
  return (
    <Card title={data.account} className="account" action={<button onClick={go}><Icon name="arrow" />Ver cajitas</button>}>
      {last && <strong className={`big num${last.y < 0 ? " bad" : ""}`}>{money(last.y)}</strong>}
      <dl className="facts">
        <div><dt>Entró en {monthName(month).split(" ")[0]}</dt><dd className="good">{money(income)}</dd></div>
        <div><dt>Gastaste</dt><dd>{money(spent)}</dd></div>
      </dl>
      {points.length > 1 && note && (
        <>
          <p className="note">{note}</p>
          <LineChart series={[{ name: "Saldo", color: "var(--chart-1)", step: true, until: last!.x, area: low.y >= 0, points }]} domain={[0, data.days.length]}
            xTicks={[1, 10, 20, data.days.length]} xLabel={String} tipLabel={(x) => (x ? day(`${month}-${String(x).padStart(2, "0")}`) : "Al empezar el mes")}
            label={note} height={150} />
        </>
      )}
      {!data.confirmed && (
        <>
          <p>Para ver cómo cambia tu saldo cada día, escribe cuánto hay en cada cajita de tu cuenta de ahorros.</p>
          <button className="primary" onClick={confirm}><Icon name="edit" />Poner saldos</button>
        </>
      )}
      {data.confirmed && !last && <p className="note">No hay saldo para {monthName(month)}. {`${month}-01` > today() ? "Aparece a medida que pasan los días." : "El registro empezó después."}</p>}
      {data.confirmed && <small>Suma de las cajitas el {day(data.confirmed)}, más los movimientos y los rendimientos estimados desde entonces.</small>}
    </Card>
  );
}

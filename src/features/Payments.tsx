import { useState } from "react";
import type { Screen } from "../App";
import { call, useData, type Agenda, type Bill, type Due, type MailState } from "../lib/api";
import { day, daysIn, money, monthName, shortMoney, today } from "../lib/format";
import { BillDialog, DueList, newBill } from "../ui/Bills";
import { Card, Legend, LineChart, type Series } from "../ui/charts";
import type { TxDraft } from "../ui/TxForm";
import { Header, Sea } from "../ui/Sea";
import { MonthPicker } from "../ui/ui";

export function Payments({ month, setMonth, min, go, openDay, register }: {
  month: string; setMonth: (m: string) => void; min: string; go: (s: Screen) => void; openDay: (date: string) => void; register: (d: TxDraft) => void;
}) {
  const agenda = useData<Agenda>("agenda", { month });
  const bills = useData<Bill[]>("bills");
  const [editing, setEditing] = useState<Bill>();
  if (!agenda || !bills) return null;
  const name = monthName(month).split(" ")[0];
  const pending = agenda.month.filter((d) => d.status !== "paid");
  const paid = agenda.month.filter((d) => d.status === "paid");
  const hidden = bills.filter((b) => !b.active);
  const edit = (id: number) => setEditing(bills.find((b) => b.id === id));
  return (
    <>
      <Header>
        <button onClick={() => setEditing(newBill)}>Agregar pago</button>
        <MonthPicker month={month} onChange={setMonth} min={min} />
      </Header>
      <Sea title={`Falta por pagar en ${name}`} value={money(pending.reduce((sum, d) => sum + (d.amount ?? 0), 0))}
        note={`${paid.length} de ${agenda.month.length} pagos hechos.${pending.some((d) => d.amount === null) ? " Las tarjetas se suman cuando llega el extracto." : ""}`} />
      <div className="board payments">
        <div className="col">
          <Card title={`Por pagar en ${name}`}>
            {pending.length === 0
              ? <p className="muted">{agenda.month.length ? `Todo lo de ${name} está pagado.` : "No hay pagos este mes. Agrega los que tengan fecha, como el arriendo o los servicios."}</p>
              : <DueList dues={pending} register={register} hints edit={edit} />}
          </Card>
          {paid.length > 0 && <Card title="Pagados"><DueList dues={paid} register={register} edit={edit} /></Card>}
          {hidden.length > 0 && (
            <Card title="Fuera del calendario">
              {hidden.map((b) => (
                <button className="value-row" key={b.id} onClick={() => setEditing(b)}><span>{b.name}</span><small>Día {b.due_day}</small></button>
              ))}
            </Card>
          )}
        </div>
        <div className="col">
          <Calendar dues={agenda.month} month={month} openDay={openDay} />
          <Needed dues={agenda.month} month={month} />
          <Mail go={go} />
        </div>
      </div>
      {editing && <BillDialog bill={editing} bills={bills} month={month} onClose={() => setEditing(undefined)} />}
    </>
  );
}

const WEEK = ["lun", "mar", "mié", "jue", "vie", "sáb", "dom"];

/** El mes de un vistazo: qué días pegan y cuáles ya están resueltos. */
function Calendar({ dues, month, openDay }: { dues: Due[]; month: string; openDay: (date: string) => void }) {
  const offset = (new Date(`${month}-01T12:00:00`).getDay() + 6) % 7;
  const now = today();
  return (
    <Card title={`Vencimientos de ${monthName(month)}`} action={<button onClick={() => openDay(month === now.slice(0, 7) ? now : `${month}-01`)}>Abrir calendario</button>}>
      <div className="calendar">
        {WEEK.map((d) => <small key={d}>{d}</small>)}
        {Array.from({ length: daysIn(month) }, (_, n) => {
          const date = `${month}-${String(n + 1).padStart(2, "0")}`;
          const due = dues.filter((d) => d.due_date === date);
          const sum = due.reduce((total, d) => total + (d.paid_amount ?? d.amount ?? 0), 0);
          const state = !due.length ? "" : due.every((d) => d.status === "paid") ? "has done" : due.some((d) => d.status === "late") ? "has missed" : "has";
          return (
            <button key={date} onClick={() => openDay(date)} className={`${state}${date === now ? " now" : ""}`} style={n ? undefined : { gridColumnStart: offset + 1 }}
              title={due.map((d) => `${d.name}: ${d.paid_amount ?? d.amount ? money((d.paid_amount ?? d.amount)!) : "según extracto"}`).join("\n") || undefined}>
              <b>{n + 1}</b>
              {due.length > 0 && <span>{sum ? shortMoney(sum) : "Tarjeta"}</span>}
            </button>
          );
        })}
      </div>
    </Card>
  );
}

/** Cuánta plata debe haber en la cuenta y para qué día. */
function Needed({ dues, month }: { dues: Due[]; month: string }) {
  const days = daysIn(month);
  const cost = (d: Due) => (d.status === "paid" ? d.paid_amount ?? d.amount ?? 0 : d.amount ?? 0);
  const steps = (list: Due[], date: (d: Due) => string) => {
    let sum = 0;
    const dayOf = (d: Due) => (date(d).slice(0, 7) < month ? 1 : date(d).slice(0, 7) > month ? days : Number(date(d).slice(8)));
    return [{ x: 0, y: 0 }, ...[...list].sort((a, b) => dayOf(a) - dayOf(b)).map((d) => ({ x: dayOf(d), y: (sum += cost(d)) }))];
  };
  const paid = dues.filter((d) => d.status === "paid");
  const total = dues.reduce((sum, d) => sum + cost(d), 0);
  const left = total - paid.reduce((sum, d) => sum + cost(d), 0);
  const cards = dues.filter((d) => d.status !== "paid" && d.amount === null).map((d) => d.name);
  const now = today();
  const series: Series[] = [
    { name: "Total que vence", color: "var(--chart-1)", step: true, area: true, points: steps(dues, (d) => d.due_date) },
  ];
  const early = dues.filter((d) => Number(d.due_date.slice(8)) <= 5).reduce((sum, d) => sum + cost(d), 0);
  const note = total === 0 ? "Aún no hay valores para este mes."
    : `${paid.length ? `Faltan ${money(left)} de ${money(total)}.` : `Son ${money(total)} en el mes.`} ${shortMoney(early)} vencen en los primeros cinco días.`;
  return (
    <Card title="Cuánto necesitas y para cuándo" note={note}>
      <Legend items={series} />
      <LineChart series={series} domain={[0, days]} xTicks={[1, 5, 10, 20, days]} xLabel={String} height={230} label={note}
        tipLabel={(x) => {
          const names = dues.filter((d) => Number(d.due_date.slice(8)) === x).map((d) => d.name);
          return `Día ${x}${names.length ? `: ${names.join(", ")}` : ""}`;
        }}
        mark={now.slice(0, 7) === month ? { x: Number(now.slice(8)), text: "Hoy" } : undefined} />
      {cards.length > 0 && <p className="note">No incluye {cards.join(" ni ")}: su valor sale del extracto.</p>}
    </Card>
  );
}

function Mail({ go }: { go: (s: Screen) => void }) {
  const mail = useData<MailState>("mail_state");
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<{ bad: boolean; text: string }>();
  if (!mail) return null;
  const check = async () => {
    setBusy(true);
    setMessage(undefined);
    try {
      const marked = await call<string[]>("mail_check");
      setMessage({ bad: false, text: marked.length ? `Clasifiqué ${marked.join(", ")}.` : "Nada nuevo que se clasifique solo." });
    } catch (e) {
      setMessage({ bad: true, text: String(e) });
    } finally {
      setBusy(false);
    }
  };
  return (
    <Card title="Comprobantes en el correo" action={mail.user
      ? <button onClick={check} disabled={busy}>{busy ? "Revisando…" : "Revisar ahora"}</button>
      : <button onClick={() => go("Ajustes")}>Conectar correo</button>}>
      <p>{mail.user
        ? `Cada día a las ${mail.hour}:00 busco los comprobantes de esta lista, los demás pagos y compras de tus bancos, y la nómina. Lo que no tenga un presupuesto claro queda en «Por clasificar».`
        : "Conecta tu Gmail y cada día buscaré los comprobantes de esta lista, los demás pagos y compras de tus bancos, y la nómina."}</p>
      {mail.last && <p className="note">Última revisión: {day(mail.last)} a las {mail.last.slice(11, 16)}.</p>}
      {message ? <p className={message.bad ? "error" : "ok"} role="status">{message.text}</p>
        : mail.error && <p className="error">{mail.error}</p>}
      {mail.unread.length > 0 && <p>Correos que no registré. Si son un pago, agrégalos a mano:</p>}
      {mail.unread.map((u) => (
        <div className="change" key={u.id}>
          <span>{u.problem}<small>{day(u.date)}, {u.sender}</small></span>
          <button onClick={() => void call("mail_dismiss", { id: u.id })} aria-label={`Descartar: ${u.problem}`}>Descartar</button>
        </div>
      ))}
    </Card>
  );
}

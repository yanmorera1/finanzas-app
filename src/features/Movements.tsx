import { useState } from "react";
import type { Screen } from "../App";
import { call, useData, type Category, type MailState, type Rule, type Tx } from "../lib/api";
import { day, daysIn, money, monthName, today } from "../lib/format";
import { Bars, Card, Columns } from "../ui/charts";
import { Inbox } from "../ui/Inbox";
import { useMailCheck } from "../ui/mail";
import type { TxDraft } from "../ui/TxForm";
import { TxRow } from "../ui/TxRow";
import { Header, Sea } from "../ui/Sea";
import { CategorySelect, MonthPicker } from "../ui/ui";
import { Icon } from "../ui/Icon";

export function Movements({ month, setMonth, edit, go }: {
  month: string; setMonth: (m: string) => void; edit: (d: TxDraft) => void; go: (s: Screen) => void;
}) {
  const [query, setQuery] = useState("");
  const [category, setCategory] = useState<number | null>(null);
  const categories = useData<Category[]>("categories");
  const list = useData<Tx[]>("tx_list", { filter: { month, query, category_id: category } });
  const mail = useData<MailState>("mail_state");
  const { busy, message, check } = useMailCheck();
  if (!categories || !list || !mail) return null;
  const dates = [...new Set(list.map((t) => t.date))];
  return (
    <>
      <Header>
        {mail.user
          ? <button onClick={check} disabled={busy}><Icon name="mail" />{busy ? "Cargando…" : "Cargar del correo"}</button>
          : <button onClick={() => go("Ajustes")}><Icon name="mail" />Conectar correo</button>}
        <MonthPicker month={month} onChange={setMonth} />
      </Header>
      <Sea title={query || category ? "Gasto en lo que muestra la lista" : `Gastado en ${monthName(month)}`} value={money(spending(list).reduce((sum, t) => sum + t.amount, 0))}
        note={`${list.length} ${list.length === 1 ? "movimiento" : "movimientos"}.`} />
      <div className="board movements">
        <div className="col">
          {message && (
            <p className={message.bad ? "error" : "ok"} role="status">
              {message.text}{!message.bad && mail.unread.length > 0 && ` No pude leer ${mail.unread.length} ${mail.unread.length === 1 ? "correo" : "correos"}: míralos en Mes, Pagos.`}
            </p>
          )}
          <Inbox edit={edit} />
        <Card>
            <div className="filters">
              <input type="search" placeholder="Buscar comercio, nota o cuenta" aria-label="Buscar" value={query} onChange={(e) => setQuery(e.target.value)} />
              <CategorySelect categories={categories} value={category} onChange={setCategory} empty="Todas las categorías" label="Filtrar por categoría" />
          </div>
          {list.length === 0 && (
            <p className="muted">{query || category ? "Ningún movimiento coincide con el filtro." : "Aún no hay movimientos este mes. Regístralos aquí o desde la barra de menús."}</p>
          )}
          {dates.map((d) => (
            <section className="day" key={d}>
              <h3>{day(d)}</h3>
              {list.filter((t) => t.date === d).map((t) => <TxRow key={t.id} t={t} edit={edit} />)}
            </section>
          ))}
        </Card>
      </div>
      <div className="col">
          <ByCategory list={list} categories={categories} picked={category} pick={setCategory} />
          <ByDay list={list} month={month} />
        <Rules />
      </div>
      </div>
    </>
  );
}

/** Comercios que se clasifican solos. */
function Rules() {
  const rules = useData<Rule[]>("rules");
  if (!rules?.length) return null;
  return (
    <Card title="Comercios recordados">
      {rules.map((r) => (
        <div className="change" key={r.id}>
          <span>{r.merchant} <span className="muted">va a {r.category}</span></span>
          <button onClick={() => void call("rule_delete", { id: r.id })} aria-label={`Olvidar ${r.merchant}`}><Icon name="close" />Olvidar</button>
        </div>
      ))}
    </Card>
  );
}

const spending = (list: Tx[]) => list.filter((t) => t.kind === "expense");
const NONE = "none";

/** En qué se fue la plata. Tocar una barra filtra la lista. */
function ByCategory({ list, categories, picked, pick }: {
  list: Tx[]; categories: Category[]; picked: number | null; pick: (id: number | null) => void;
}) {
  const sums = new Map<string, number>();
  for (const t of spending(list)) {
    const c = categories.find((c) => c.id === t.category_id);
    const key = String((picked === null ? c?.parent_id : null) ?? c?.id ?? NONE);
    sums.set(key, (sums.get(key) ?? 0) + t.amount);
  }
  const rows = [...sums].filter(([, v]) => v > 0).sort((a, b) => b[1] - a[1])
    .map(([key, value]) => ({ key, value, name: categories.find((c) => String(c.id) === key)?.name ?? "Sin categoría" }));
  const total = rows.reduce((sum, r) => sum + r.value, 0);
  return (
    <Card title="En qué se fue" note={rows.length ? `${money(total)} en lo que muestra la lista.${picked === null ? " Toca una barra para filtrar." : ""}` : undefined}
      action={picked !== null && <button onClick={() => pick(null)}><Icon name="close" />Ver todas</button>}>
      {rows.length ? <Bars rows={rows} onPick={(key) => key !== NONE && pick(Number(key))} /> : <p className="muted">Aquí verás el gasto por categoría cuando registres movimientos.</p>}
    </Card>
  );
}

/** Qué días se fue la plata, para reconocer los picos. */
function ByDay({ list, month }: { list: Tx[]; month: string }) {
  const totals = Array<number>(daysIn(month)).fill(0);
  for (const t of spending(list)) if (t.date.startsWith(month)) totals[Number(t.date.slice(8)) - 1] += t.amount;
  const top = Math.max(...totals);
  if (top <= 0) return null;
  const peak = totals.indexOf(top);
  const quiet = totals.filter((v, n) => v <= 0 && `${month}-${String(n + 1).padStart(2, "0")}` <= today()).length;
  const date = (n: number) => day(`${month}-${String(n + 1).padStart(2, "0")}`);
  return (
    <Card title="Gasto por día" note={`El día más alto fue el ${date(peak)}, con ${money(top)}.${quiet ? ` ${quiet} ${quiet === 1 ? "día" : "días"} sin gastos.` : ""}`}>
      <Columns names={["Gasto"]} label="Gasto por día" every={7}
        columns={totals.map((value, n) => ({ key: String(n), label: String(n + 1), tip: date(n), value }))} />
    </Card>
  );
}

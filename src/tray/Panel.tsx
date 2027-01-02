import { getCurrentWindow, LogicalSize } from "@tauri-apps/api/window";
import { useEffect, useRef, useState, type FormEvent } from "react";
import { call, useData, type Account, type Agenda, type Category, type Debt, type Project, type Summary, type Tx } from "../lib/api";
import { currentMonth, money, monthName, parseMoney, percent, shortDay, shortMonth, today } from "../lib/format";
import { forecast } from "../lib/forecast";
import { paidPct } from "../lib/goal";
import { when } from "../ui/Bills";
import { CategorySelect, Meter, MoneyInput } from "../ui/ui";
import { Icon } from "../ui/Icon";

/** Días que caben en la gráfica del panel. */
const SHOWN = 14;

export function Panel() {
  const start = useData<string>("start_month");
  return start ? <Content start={start} /> : null;
}

function Content({ start }: { start: string }) {
  const month = currentMonth() > start ? currentMonth() : start;
  const s = useData<Summary>("summary", { month });
  const agenda = useData<Agenda>("agenda", { month });
  const projects = useData<Project[]>("projects");
  const pending = useData<Tx[]>("tx_list", { filter: { pending: true } });
  const accounts = useData<Account[]>("accounts");
  const categories = useData<Category[]>("categories");
  const debts = useData<Debt[]>("debts");
  const txs = useData<Tx[]>("tx_list", { filter: { month } });
  const box = useRef<HTMLDivElement>(null);
  const ready = Boolean(s && agenda && projects && debts && txs && pending && accounts && categories);
  useEffect(() => {
    if (!box.current) return;
    // La ventana toma el alto del contenido.
    const fit = new ResizeObserver(([e]) => {
      void getCurrentWindow().setSize(new LogicalSize(340, Math.ceil(e.borderBoxSize[0].blockSize)));
    });
    fit.observe(box.current);
    return () => fit.disconnect();
  }, [ready]);
  if (!s || !agenda || !projects || !debts || !txs || !pending || !accounts || !categories) return null;
  const days = forecast(s, txs, today());
  const from = month === currentMonth() ? Math.min(Number(today().slice(8)) - 1, days.length - SHOWN) : 0;
  const ahead = days.slice(from, from + SHOWN);
  const top = Math.max(1, ...ahead.map((d) => Math.max(0, d.left) + d.out));
  const owed = debts.filter((d) => d.balance > 0);
  return (
    <div className="panel" ref={box}>
      <button className="panel-sea" onClick={() => call("open_main")} title="Abrir Finanzas">
        <span>{s.available < 0 ? "Te falta en" : "Libre en"} {monthName(month).split(" ")[0]}</span>
        <strong className="figure">{money(Math.abs(s.available))}</strong>
        <span className="panel-days" role="img" aria-label={`Lo que queda del ${ahead[0].n} al ${ahead.at(-1)!.n}`}>
          {ahead.map((d) => (
            <span key={d.n} title={`${d.n}: quedan ${money(d.left)}`}>
              {d.out > 0 && <i className="out" style={{ height: `${(d.out / top) * 100}%` }} />}
              <i className="left" style={{ height: `${(Math.max(0, d.left) / top) * 100}%` }} />
            </span>
          ))}
        </span>
        <span className="ends"><span>{shortDay(ahead[0].date)}</span><span>{shortDay(ahead.at(-1)!.date)}</span></span>
      </button>
      {agenda.next.length > 0 && (
        <section>
          <h2>Próximos pagos</h2>
          {agenda.next.slice(0, 3).map((d) => (
            <div className="panel-due" key={`${d.name}${d.period}`}>
              <input type="checkbox" className="round" checked={false} aria-label={`${d.name}: pagado`} title="Marcar como pagado"
                onChange={() => void (d.bill_id === null ? call("open_main") : call("bill_pay", {
                  id: d.bill_id, period: d.period, date: today(), amount: d.amount, accountId: null,
                }))} />
              <span>{d.name} <small className={d.status === "late" ? "bad" : ""} title={when(d)}>{shortDay(d.due_date)}</small></span>
              <span className="num">{d.amount === null ? "Según extracto" : money(d.amount)}</span>
            </div>
          ))}
        </section>
      )}
      {pending.length > 0 && (
        <section>
          <h2>Por clasificar ({pending.length})</h2>
          {pending.slice(0, 4).map((t) => (
            <div className="panel-tx" key={t.id}>
              <span>{t.merchant ?? t.note ?? "Gasto"}<small>{money(t.amount)}</small></span>
              <CategorySelect categories={categories} value={null} empty="Categoría" label={`Categoría de ${t.merchant ?? "gasto"}`}
                onChange={(id) => id && void call("tx_categorize", { id: t.id, categoryId: id, remember: false })} />
            </div>
          ))}
        </section>
      )}
      {projects.length > 0 && (
        <section>
          <h2>Proyectos</h2>
          {projects.slice(0, 3).map((p) => {
            const pct = p.fee && p.installments.length ? paidPct(p) : p.target ? p.pct : null;
            return (
              <div className="line" key={p.id}>
                <span>{p.name}</span><span className="num">{pct === null ? money(p.saved + p.paid) : percent(pct, 1)}</span>
                {pct !== null && <Meter full value={pct} max={100} label={percent(pct, 1)} />}
              </div>
            );
          })}
        </section>
      )}
      {owed.length > 0 && (
        <section>
          <h2>Deudas</h2>
          {owed.slice(0, 3).map((d) => (
            <div className="line" key={d.id}><span>{d.name} {d.payoff && <small>hasta {shortMonth(d.payoff)}</small>}</span><span className="num">{money(d.balance)}</span></div>
          ))}
        </section>
      )}
      <Cash accounts={accounts} categories={categories} />
    </div>
  );
}

function Cash({ accounts, categories }: { accounts: Account[]; categories: Category[] }) {
  const [text, setText] = useState("");
  const [category, setCategory] = useState<number | null>(categories.find((c) => c.name === "Comida")?.id ?? null);
  const [status, setStatus] = useState<{ bad: boolean; text: string }>();
  const account = accounts.find((a) => a.type === "cash");
  const save = async (e: FormEvent) => {
    e.preventDefault();
    const amount = parseMoney(text);
    if (!amount) return setStatus({ bad: true, text: "Escribe un monto" });
    if (!account) return setStatus({ bad: true, text: "Agrega una cuenta de efectivo en Ajustes" });
    try {
      await call("tx_save", {
        id: null,
        input: { date: today(), kind: "expense", amount, account_id: account.id, counter_account_id: null, category_id: category, merchant: null, note: null },
      });
      setText("");
      setStatus({ bad: false, text: `${money(amount)} guardados` });
    } catch (e) {
      setStatus({ bad: true, text: String(e) });
    }
  };
  return (
    <form className="cash" onSubmit={save}>
      <h2>Gasto en efectivo</h2>
      <div className="row">
        <MoneyInput value={text} onChange={(v) => { setText(v); setStatus(undefined); }} label="Monto" autoFocus />
        <CategorySelect categories={categories} value={category} onChange={setCategory} label="Categoría" empty="Decidir después" />
      </div>
      <div className="actions">
        <span className={status?.bad ? "bad" : "good"} role="status">{status?.text}</span>
        <span className="spacer" />
        <button className="primary"><Icon name="check" />Guardar</button>
      </div>
    </form>
  );
}

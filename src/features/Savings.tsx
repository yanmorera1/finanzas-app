import { useState } from "react";
import { call, useData, type BoxState, type Cdt, type Category, type MonthPlan, type Project, type Saving, type Savings } from "../lib/api";
import { budgetMonth, day, daysBetween, fullDate, money, moneyInput, monthName, parseMoney, parseRate, percent, rateInput, today } from "../lib/format";
import { toAssign } from "../ui/Assigned";
import { Card } from "../ui/charts";
import { newSaving, SavingDialog } from "../ui/SavingDialog";
import { Header } from "../ui/Sea";
import { Dialog, Field, Form, MoneyInput } from "../ui/ui";
import { Icon } from "../ui/Icon";

const newBox = { id: null, name: "", items: [] as number[] };
type BoxDraft = { id: number | null; name: string; items: number[]; box?: BoxState };

const gap = (n: number) => `${money(Math.abs(n))} ${n < 0 ? "menos" : "más"}`;

/** La cuenta de ahorros por dentro: cajitas, lo supuesto contra lo real y los CDT. */
export function SavingsScreen({ start }: { start: string }) {
  const data = useData<Savings>("savings", { date: today() });
  const plan = useData<MonthPlan>("month_plan", { month: budgetMonth(today(), start) });
  const categories = useData<Category[]>("categories");
  const projects = useData<Project[]>("projects");
  const [confirming, setConfirming] = useState(false);
  const [box, setBox] = useState<BoxDraft>();
  const [cdt, setCdt] = useState<Saving>();
  if (!data || !plan || !categories || !projects) return null;
  const topOf = (id: number | null) => categories.find((c) => c.id === id)?.parent_id ?? id;
  const taken = new Set(data.boxes.flatMap((b) => b.items.map((i) => i.item_id)));
  const loose = toAssign(plan).filter((l) => !taken.has(l.item_id));
  const groups = categories
    .map((c) => ({ name: c.name, items: loose.filter((l) => topOf(l.category_id) === c.id).map((l) => l.item_id) }))
    .filter((g) => g.items.length);
  const locked = data.cdts.filter((c) => !c.matured);
  const facts = ([["Entró", "income"], ["Gastaste", "spent"], ["Rindió", "yields"], ["CDT", "cdt"]] as const)
    .map(([name, key]) => [name, data.boxes.reduce((sum, b) => sum + b[key], 0)] as const)
    .filter(([name, value]) => name !== "CDT" || value !== 0);
  return (
    <>
      <Header><button onClick={() => setBox(newBox)}><Icon name="plus" />Nueva cajita</button></Header>
      <div className="board savings-board">
        <div className="col">
          <Card title={data.account} className="account" action={data.confirmed && <button onClick={() => setConfirming(true)}><Icon name="edit" />Actualizar saldos</button>}>
            {data.balance !== null && data.confirmed ? (
              <>
                <strong className={`big num${data.balance < 0 ? " bad" : ""}`}>{money(data.balance)}</strong>
                {data.confirmed !== data.date && <dl className="facts">{facts.map(([k, v]) => <div key={k}><dt>{k}</dt><dd>{money(v)}</dd></div>)}</dl>}
                <small>{data.confirmed === data.date ? "Suma de los saldos reales que escribiste hoy." : `Es lo que debería haber, desde los saldos reales del ${day(data.confirmed)}.`}{locked.length > 0 && ` No incluye ${money(locked.reduce((sum, c) => sum + c.saving.amount, 0))} en CDT.`}</small>
              </>
            ) : (
              <>
                <p>Crea las cajitas o bolsillos que tienes en tu banco y escribe cuánto hay en cada una. La suma es el saldo de tu cuenta y el punto de partida del calendario.</p>
                {today() < `${start}-01` && <p className="note">El registro empieza en {monthName(start)}, así que conviene poner los saldos del día anterior.</p>}
                <button className="primary" onClick={() => setConfirming(true)}><Icon name="edit" />Poner saldos</button>
              </>
            )}
          </Card>
          <Card title="Cajitas" className="boxes">
            {data.boxes.map((b) => (
              <button key={b.id} className="box-row" onClick={() => setBox({ id: b.id, name: b.name, items: b.items.map((i) => i.item_id), box: b })}>
                <span>{b.name}{b.rate_ea ? <small> {percent(b.rate_ea * 100, 2)} anual</small> : null}</span>
                <span className={`num${(b.balance ?? 0) < 0 ? " bad" : ""}`}>{b.balance === null ? "Sin saldo" : money(b.balance)}</span>
                <small>{b.items.length ? b.items.map((i) => i.name).filter((n) => n !== b.name).join(", ") : b.main ? "Lo que no está en ninguna cajita" : "Sin presupuestos"}</small>
                <small className="num">{moved(b)}</small>
                {b.balance !== null && b.balance > 0 && data.balance! > 0 && <i style={{ width: `${Math.min(1, b.balance / data.balance!) * 100}%` }} />}
              </button>
            ))}
          </Card>
        </div>
        <div className="col">
          <Contrast data={data} />
          <Card title="CDT" action={<button onClick={() => setCdt(newSaving(projects.length === 1 ? projects[0].id : null, "cdt"))}><Icon name="plus" />Agregar CDT</button>} note={data.cdts.length ? "Bloqueados hasta que vencen. Los que son de un proyecto también aparecen allá. No suman al saldo de la cuenta." : "No tienes CDT."}>
            {data.cdts.map((c) => <CdtRow key={c.saving.id} c={c} boxes={data.boxes} edit={() => setCdt(c.saving)} />)}
          </Card>
          {groups.length > 0 && (
            <Card title="Presupuestos sin cajita" note="Mientras no tengan una, lo que asignas y gastas en ellos se cuenta fuera de cajitas.">
              {groups.map((g) => (
                <div className="change" key={g.name}>
                  <span>{g.name}<small>{loose.filter((l) => g.items.includes(l.item_id)).map((l) => l.name).filter((n) => n !== g.name).join(", ")}</small></span>
                  <button aria-label={`Crear cajita para ${g.name}`} onClick={() => setBox({ id: null, name: data.boxes.some((b) => b.name === g.name) ? "" : g.name, items: g.items })}><Icon name="plus" />Crear cajita</button>
                </div>
              ))}
            </Card>
          )}
        </div>
      </div>
      {confirming && <BalancesDialog onClose={() => setConfirming(false)} />}
      {box && <BoxDialog draft={box} data={data} plan={plan} categories={categories} onClose={() => setBox(undefined)} />}
      {cdt && <SavingDialog saving={cdt} onClose={() => setCdt(undefined)} />}
    </>
  );
}

/** Qué ha pasado en la cajita desde el último saldo real. */
function moved(b: BoxState): string {
  const parts = [
    b.income && `entró ${money(b.income)}`,
    b.assigned && (b.assigned > 0 ? `asignaste ${money(b.assigned)}` : `pasaste ${money(-b.assigned)} a cajitas`),
    b.spent && `gastaste ${money(b.spent)}`,
    b.cdt && (b.cdt > 0 ? `volvieron ${money(b.cdt)} de un CDT` : `pasaste ${money(-b.cdt)} a un CDT`),
    b.yields && `rindió ${money(b.yields)}`,
  ].filter(Boolean).join(", ");
  return parts && parts[0].toUpperCase() + parts.slice(1);
}

function Contrast({ data }: { data: Savings }) {
  const [last, ...older] = data.checks;
  if (!last) {
    return (
      <Card title="Supuesto y real">
        <p className="muted">{data.confirmed
          ? "La próxima vez que actualices los saldos verás aquí en qué cajitas hay más o menos de lo que debería."
          : "Se compara desde la segunda vez que escribas los saldos."}</p>
      </Card>
    );
  }
  const off = last.real - last.expected;
  const rows = last.boxes.filter((b) => b.real !== b.expected);
  return (
    <Card title="Supuesto y real" note={off === 0 ? `El ${day(last.date)} el total cuadró con lo supuesto.` : `El ${day(last.date)} había ${gap(off)} de lo supuesto.${off < 0 ? " Puede faltar un gasto por registrar." : " Puede faltar un ingreso, o sobrar un gasto."}`}>
      {rows.length > 0 && (
        <table className="contrast">
          <thead><tr><th>Cajita</th><th>Supuesto</th><th>Real</th><th>Diferencia</th></tr></thead>
          <tbody>
            {rows.map((b) => <Compared key={b.name} name={b.name} expected={b.expected} real={b.real} />)}
          </tbody>
          <tfoot><Compared name="Toda la cuenta" expected={last.expected} real={last.real} /></tfoot>
        </table>
      )}
      {older.length > 0 && (
        <details>
          <summary>Saldos anteriores</summary>
          {older.map((c) => (
            <div className="change" key={c.date}><span>{fullDate(c.date)}</span><span className="num">{c.real === c.expected ? "Cuadró" : gap(c.real - c.expected)}</span></div>
          ))}
        </details>
      )}
    </Card>
  );
}

function Compared({ name, expected, real }: { name: string; expected: number; real: number }) {
  const off = real - expected;
  return (
    <tr>
      <th scope="row">{name}</th><td>{money(expected)}</td><td>{money(real)}</td>
      <td className={off < 0 ? "bad" : off > 0 ? "good" : ""}>{off > 0 && "+"}{money(off)}</td>
    </tr>
  );
}

function CdtRow({ c, boxes, edit }: { c: Cdt; boxes: BoxState[]; edit: () => void }) {
  const s = c.saving;
  const home = boxes.find((b) => b.id === s.box_id)?.name;
  const left = s.available_from ? daysBetween(today(), s.available_from) : 0;
  const when = !s.available_from ? "Falta la fecha en que vence"
    : c.matured ? `Venció el ${fullDate(s.available_from)}${home ? ` y volvió a «${home}»` : ""}`
      : `Vence el ${fullDate(s.available_from)}, en ${left} ${left === 1 ? "día" : "días"}${home ? `, y vuelve a «${home}»` : ""}`;
  const gains = c.at_maturity === null ? "Agrega la tasa y las fechas para ver cuánto rinde"
    : c.matured ? `Rindió ${money(c.at_maturity)} después de la retención`
      : `Lleva ${money(c.earned ?? 0)} y al vencer habrá rendido ${money(c.at_maturity)}, después de la retención`;
  return (
    <button className="box-row" onClick={edit}>
      <span>{s.label}{s.rate_ea ? <small> {percent(s.rate_ea * 100, 2)} anual</small> : null}</span>
      <span className="num">{money(s.amount)}</span>
      <small className="wide">{when}.</small>
      <small className="wide">{gains}.</small>
    </button>
  );
}

function BoxDialog({ draft, data, plan, categories, onClose }: {
  draft: BoxDraft; data: Savings; plan: MonthPlan; categories: Category[]; onClose: () => void;
}) {
  const main = draft.box?.main ?? false;
  const others = data.boxes.filter((b) => !b.main && b.id !== draft.id);
  const before = draft.box ? draft.box.rate_ea : others.find((b) => b.rate_ea)?.rate_ea ?? null;
  const [name, setName] = useState(draft.name);
  const [rate, setRate] = useState(rateInput(before));
  const [items, setItems] = useState(draft.items);
  const [all, setAll] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const lines = toAssign(plan);
  const groups = categories
    .map((c) => ({ c, lines: lines.filter((l) => (categories.find((x) => x.id === l.category_id)?.parent_id ?? l.category_id) === c.id) }))
    .filter((g) => g.lines.length);
  const toggle = (ids: number[], on: boolean) => setItems([...items.filter((i) => !ids.includes(i)), ...(on ? ids : [])]);
  const save = async () => {
    await call("box_save", { input: { id: draft.id, name, rate_ea: parseRate(rate), items, all } });
    onClose();
  };
  const remove = async () => {
    if (!confirming) return setConfirming(true);
    await call("box_delete", { id: draft.id });
    onClose();
  };
  return (
    <Dialog title={draft.id ? draft.name : "Nueva cajita"} onClose={onClose}>
      <Form submit={save} action="Guardar" onCancel={onClose}
        extra={draft.id && !main && <button type="button" className="danger" onClick={remove}><Icon name="trash" />{confirming ? "Confirmar: eliminar" : "Eliminar"}</button>}>
        <div className="row">
          {!main && <Field label="Nombre"><input value={name} onChange={(e) => setName(e.target.value)} autoFocus /></Field>}
          <Field label="Rendimiento anual (%)"><input inputMode="decimal" value={rate} placeholder="Sin rendimiento" onChange={(e) => setRate(e.target.value)} /></Field>
        </div>
        {!main && others.length > 0 && draft.id && rate !== rateInput(before) && (
          <label className="check"><input type="checkbox" checked={all} onChange={(e) => setAll(e.target.checked)} />Usar esta tasa en todas las cajitas</label>
        )}
        {confirming && <p className="note">Su plata pasará a contarse fuera de cajitas. En tu banco no cambia nada.</p>}
        {!main && (
          <>
          <h3>Presupuestos que guardas aquí</h3>
          <div className="picker" role="group" aria-label="Presupuestos que guardas aquí">
            {groups.map(({ c, lines }) => {
              const ids = lines.map((l) => l.item_id);
              const picked = ids.filter((i) => items.includes(i)).length;
              return (
                <div key={c.id}>
                  <label className="check">
                    <input type="checkbox" checked={picked === ids.length} ref={(el) => { if (el) el.indeterminate = picked > 0 && picked < ids.length; }}
                      onChange={(e) => toggle(ids, e.target.checked)} /><b>{c.name}</b>
                  </label>
                  {(lines.length > 1 || lines[0].name !== c.name) && lines.map((l) => {
                    const home = others.find((b) => b.items.some((i) => i.item_id === l.item_id));
                    return (
                      <label className="check sub" key={l.item_id}>
                        <input type="checkbox" checked={items.includes(l.item_id)} onChange={(e) => toggle([l.item_id], e.target.checked)} />
                        {l.name}{home && <small>en «{home.name}»</small>}
                      </label>
                    );
                  })}
                </div>
              );
            })}
          </div>
          </>
        )}
      </Form>
    </Dialog>
  );
}

/** Los saldos reales de todas las cajitas en un día, contra lo que debería haber. */
export function BalancesDialog({ onClose }: { onClose: () => void }) {
  const now = today();
  const [date, setDate] = useState(now);
  const data = useData<Savings>("savings", { date: date || now });
  const [texts, setTexts] = useState<Record<number, string>>({});
  const [included, setIncluded] = useState<Record<number, boolean>>({});
  if (!data) return null;
  const again = data.confirmed === date;
  const rows = data.boxes.map((b) => {
    const cdts = data.cdts.filter((c) => !c.matured && c.saving.box_id === b.id && (c.saving.opened_on ?? "") <= date);
    const inside = cdts.reduce((sum, c) => sum + c.saving.amount + (c.earned ?? 0), 0);
    const typed = parseMoney(texts[b.id] ?? "");
    const guess = (again ? b.balance : b.expected) ?? 0;
    return { b, inside, guess, typed, real: typed === null ? guess : typed - (included[b.id] ? inside : 0) };
  });
  const total = rows.reduce((sum, r) => sum + r.real, 0);
  const compare = data.boxes.some((b) => b.expected !== null);
  const off = total - rows.reduce((sum, r) => sum + (r.b.expected ?? 0), 0);
  const save = async () => {
    if (!date) throw new Error("Elige la fecha");
    if (data.date !== date) throw new Error("Espera un momento y vuelve a guardar");
    if (!again && !compare && rows.every((r) => r.typed === null)) throw new Error("Escribe cuánto hay en las cajitas");
    const short = rows.find((r) => r.real < 0);
    if (short) throw new Error(`El saldo de «${short.b.name}» no puede ser negativo`);
    await call("boxes_confirm", { date, real: rows.map((r) => ({ id: r.b.id, balance: r.real })) });
    onClose();
  };
  const remove = async () => {
    await call("boxes_unconfirm", { date });
    onClose();
  };
  return (
    <Dialog title="Saldos reales" onClose={onClose}>
      <Form submit={save} action="Guardar" onCancel={onClose}
        extra={again && <button type="button" className="danger" onClick={remove}><Icon name="trash" />Borrar los de este día</button>}>
        <Field label="Al terminar el"><input type="date" value={date} max={now} onChange={(e) => setDate(e.target.value)} /></Field>
        <div className="reals">
          {rows.map(({ b, inside, guess, typed, real }) => (
            <div key={b.id}>
              <span>{b.name}</span>
              <MoneyInput label={`Saldo de ${b.name}`} value={texts[b.id] ?? ""} placeholder={guess > 0 ? moneyInput(guess) : "0"} onChange={(t) => setTexts({ ...texts, [b.id]: t })} />
              {inside > 0 && (
                <label className="check">
                  <input type="checkbox" checked={included[b.id] ?? false} onChange={(e) => setIncluded({ ...included, [b.id]: e.target.checked })} />
                  <span>Escribí el «Total», con el CDT incluido<small>{included[b.id] && typed !== null ? `Resto ${money(inside)}: quedan ${money(real)} disponibles.` : `El CDT de ${money(inside)} va aparte. Escribe solo lo disponible (en Nu, «Disponible siempre»), o marca esta casilla.`}</small></span>
                </label>
              )}
              {b.expected !== null && typed !== null && real !== b.expected && <small className="off">{gap(real - b.expected)} de lo supuesto ({money(b.expected)})</small>}
            </div>
          ))}
          <div className="total"><b>Suma</b><b className="num">{money(total)}</b>{compare && off !== 0 && <small className="off">{gap(off)} de lo supuesto</small>}</div>
        </div>
        <p className="hint">La suma debe dar el saldo de tu cuenta en el banco, sin los CDT. {compare || again ? "Lo que dejes vacío se guarda con el valor en gris." : "Lo que dejes vacío queda en cero."} Los movimientos de ese día se dan por incluidos.</p>
      </Form>
    </Dialog>
  );
}

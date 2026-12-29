import { useData, type Debt, type Project, type Saving, type Savings } from "../lib/api";
import { fullDate, money, percent, today } from "../lib/format";
import { initialFee } from "../lib/goal";
import { Banks } from "../ui/Banks";
import { Card } from "../ui/charts";
import { SOURCES } from "../ui/SavingDialog";
import { Sea } from "../ui/Sea";
import { SavingsScreen } from "./Savings";

const total = <T,>(list: T[], of: (x: T) => number) => list.reduce((sum, x) => sum + of(x), 0);

/** Alto de la gráfica en px, el mismo de `.pillars .up`: la deuda baja con la misma escala. */
const UP = 150;

/** Dónde está la plata: lo ahorrado, lo que ya se invirtió en proyectos y lo que se debe. */
export function AccountsScreen({ start }: { start: string }) {
  const projects = useData<Project[]>("projects");
  const loose = useData<Saving[]>("loose_savings");
  const debts = useData<Debt[]>("debts");
  const account = useData<Savings>("savings", { date: today() });
  if (!projects || !loose || !debts || !account) return null;
  const savings = [...projects.flatMap((p) => p.savings.map((s) => ({ ...s, project: p.name }))), ...loose.map((s) => ({ ...s, project: "" }))].filter((s) => s.saved);
  const owed = debts.filter((d) => d.balance > 0);
  const invested = projects.filter((p) => p.paid > 0 || (p.fee && initialFee(p) > 0)).map((p) => ({ p, left: Math.max(0, initialFee(p) - p.paid) }));
  const [saved, paid, debt] = [total(savings, (s) => s.amount), total(invested, (x) => x.p.paid), total(owed, (d) => d.balance)];
  const left = total(invested, (x) => x.left);
  const sources = Object.entries(SOURCES).map(([key, name]) => ({ key, name, value: total(savings.filter((s) => s.source === key), (s) => s.amount) })).filter((s) => s.value > 0);
  const top = Math.max(1, ...invested.map((x) => x.p.paid + x.left), ...sources.map((s) => s.value));
  const height = (v: number) => `${(v / Math.max(top, debt)) * 100}%`;
  const names = (list: string[]) => (list.length > 3 ? `${list.slice(0, 2).join(", ")} y ${list.length - 2} más` : list.join(", "));
  return (
    <>
      <Sea title="Ahorrado" value={money(saved)} note={names(sources.map((s) => s.name)) || "Agrega tus ahorros en Proyectos o como CDT."} side={(
        <>
          {invested.length > 0 && (
            <div className="invested"><h2>Invertido</h2><strong className="figure">{money(paid)}</strong>
              <p>{left > 0 ? `Pagarás ${money(left)} más y llegará a ${money(paid + left)}` : names(invested.map((x) => x.p.name))}</p></div>
          )}
          <div className="owed"><h2>Debes</h2><strong className="figure">{money(debt)}</strong><p>{names(owed.map((d) => d.name)) || "Nada por ahora"}</p></div>
        </>
      )}>
        <p className="sum">Lo ahorrado y lo invertido, menos lo que debes, suman <b>{money(saved + paid - debt)}</b>.</p>
        <ul className="pillars">
          {invested.map(({ p, left }) => (
            <li key={p.id}>
              <span className="up">
                {left > 0 && <><small>Por pagar {money(left)}</small><i className="rest" style={{ height: height(left) }} /></>}
                <i className="sun" style={{ height: height(p.paid) }} />
              </span>
              <span className="base">{p.name}<b>{money(p.paid)} pagados</b></span>
            </li>
          ))}
          {sources.map((s) => (
            <li key={s.key}><span className="up"><i style={{ height: height(s.value) }} /></span><span className="base">{s.name}<b>{money(s.value)}</b></span></li>
          ))}
          {debt > 0 && <li className="debt-pillar"><span className="up"><span className="base">Deudas<b>{money(debt)}</b></span></span><span className="down"><i style={{ height: (debt / Math.max(top, debt)) * UP }} /></span></li>}
        </ul>
      </Sea>
      <div className="board accounts">
        <div className="col">
          <Card title="Dónde está">
            <table>
              <thead><tr><th scope="col">Producto</th><th scope="col">Proyecto</th><th scope="col">Rinde</th><th scope="col">Vence</th><th scope="col">Saldo</th></tr></thead>
              <tbody>
                {invested.filter((x) => x.p.paid > 0).map(({ p }) => <Row key={`p${p.id}`} name={p.fee ? "Cuota inicial" : "Pagado"} project={p.name} value={money(p.paid)} />)}
                {savings.map((s) => (
                  <Row key={s.id} name={s.label} project={s.project} rate={s.rate_ea} until={s.available_from} value={money(s.amount)} />
                ))}
                <Row name={account.account} project="" rate={account.boxes.find((b) => b.rate_ea)?.rate_ea} value={account.balance === null ? "Por ingresar" : money(account.balance)} />
              </tbody>
            </table>
            <p className="note">El saldo de {account.account} es para los gastos del mes y no suma en lo ahorrado.</p>
          </Card>
        </div>
        <div className="col"><Banks /></div>
      </div>
      <SavingsScreen start={start} />
    </>
  );
}

function Row({ name, project, rate, until, value }: { name: string; project: string; rate?: number | null; until?: string | null; value: string }) {
  return (
    <tr><th scope="row">{name}</th><td>{project}</td><td>{rate ? percent(rate * 100, 2) : ""}</td><td>{until ? fullDate(until) : ""}</td><td>{value}</td></tr>
  );
}

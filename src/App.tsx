import { useEffect, useRef, useState } from "react";
import { AccountsScreen } from "./features/Accounts";
import { Budget } from "./features/Budget";
import { CalendarScreen } from "./features/Calendar";
import { Dashboard } from "./features/Dashboard";
import { Debts } from "./features/Debts";
import { Movements } from "./features/Movements";
import { Payments } from "./features/Payments";
import { Projects } from "./features/Projects";
import { SettingsScreen } from "./features/Settings";
import { useData, type Agenda, type Summary } from "./lib/api";
import { currentMonth, today } from "./lib/format";
import { TxDialog, type TxDraft } from "./ui/TxForm";
import { SeaContext, Views, type SeaSlots } from "./ui/Sea";
import { Icon, type IconName } from "./ui/Icon";

const SCREENS = ["Mes", "Presupuesto", "Movimientos", "Cuentas", "Deudas", "Proyectos", "Ajustes"] as const;
const ICONS: Record<(typeof SCREENS)[number], IconName> = {
  Mes: "calendar", Presupuesto: "budget", Movimientos: "list", Cuentas: "wallet", Deudas: "card", Proyectos: "flag", Ajustes: "edit",
};
export type Screen = (typeof SCREENS)[number];
const MONTH_VIEWS = [["Resumen", "Resumen"], ["Pagos", "Pagos"], ["Calendario", "Calendario"]] as const;
type MonthView = (typeof MONTH_VIEWS)[number][0];

export function App() {
  const start = useData<string>("start_month");
  return start ? <Shell start={start} /> : null;
}

function Shell({ start }: { start: string }) {
  const active = currentMonth() > start ? currentMonth() : start;
  const [screen, setScreen] = useState<Screen>("Mes");
  const [view, setView] = useState<MonthView>("Resumen");
  const [month, setMonth] = useState(active);
  // Los movimientos anteriores al arranque siguen a la vista, así que esta pantalla lleva su propio mes.
  const [txMonth, setTxMonth] = useState(currentMonth);
  const [date, setDate] = useState(today);
  const [views, setViews] = useState<HTMLElement | null>(null);
  const [controls, setControls] = useState<HTMLElement | null>(null);
  const [hero, setHero] = useState<HTMLElement | null>(null);
  const slots: SeaSlots = { views, controls, hero };
  const page = useRef<HTMLDivElement>(null);
  const [draft, setDraft] = useState<TxDraft | null>(null);
  const pending = useData<Summary>("summary", { month })?.pending_count ?? 0;
  const late = useData<Agenda>("agenda", { month: active })?.next.filter((d) => d.status === "late").length ?? 0;
  const counts: Partial<Record<Screen, [number, string]>> = { Movimientos: [pending, "Por clasificar"], Mes: [late, "Pagos vencidos sin marcar"] };

  useEffect(() => page.current?.scrollTo(0, 0), [screen, view]);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(e.metaKey || e.ctrlKey) || document.querySelector("dialog[open]")) return;
      const n = Number(e.key);
      if (e.key === "n") setDraft({});
      else if (e.key === ",") setScreen("Ajustes");
      else if (n >= 1 && n < SCREENS.length) setScreen(SCREENS[n - 1]);
      else return;
      e.preventDefault();
    };
    addEventListener("keydown", onKey);
    return () => removeEventListener("keydown", onKey);
  }, []);

  const openDay = (to: string) => {
    setDate(to);
    setScreen("Mes");
    setView("Calendario");
  };
  const months = { month, setMonth, min: start };
  return (
    <SeaContext.Provider value={slots}>
      <div className="app" ref={page}>
        <div className="bar" data-tauri-drag-region>
          <nav className="glass tabs" aria-label="Secciones">
            {SCREENS.filter((s) => s !== "Ajustes").map((s) => (
              <button key={s} aria-current={s === screen ? "page" : undefined} onClick={() => setScreen(s)}>
                <Icon name={ICONS[s]} />{s}{(counts[s]?.[0] ?? 0) > 0 && <span className="count" title={counts[s]![1]}>{counts[s]![0]}</span>}
              </button>
            ))}
          </nav>
          <span className="spacer" data-tauri-drag-region />
          <button className="glass settings-button" aria-label="Ajustes" title="Ajustes (⌘,)" aria-current={screen === "Ajustes" ? "page" : undefined} onClick={() => setScreen("Ajustes")}>
            <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 7h9M17 7h3M4 17h3M11 17h9M15 4.800v4.400M9 14.800v4.400" /></svg>
          </button>
          <button className="sun" onClick={() => setDraft({})} title="Registrar movimiento (⌘N)"><Icon name="plus" />Registrar</button>
        </div>
        <header className="sea">
          <div className="tools"><div ref={setViews} /><div className="controls" ref={setControls} /></div>
          <div className="hero" ref={setHero} />
        </header>
        <main key={screen}>
          {screen === "Mes" && <Views label="Vistas del mes" items={MONTH_VIEWS} value={view} onChange={setView} />}
          {screen === "Mes" && view === "Resumen" && <Dashboard {...months} go={setScreen} openDay={openDay} register={setDraft} />}
          {screen === "Mes" && view === "Pagos" && <Payments {...months} go={setScreen} openDay={openDay} register={setDraft} />}
          {screen === "Mes" && view === "Calendario" && <CalendarScreen go={setScreen} date={date} setDate={setDate} open={setDraft} />}
          {screen === "Presupuesto" && <Budget min={start} register={setDraft} />}
          {screen === "Movimientos" && <Movements month={txMonth} setMonth={setTxMonth} edit={setDraft} go={setScreen} />}
          {screen === "Cuentas" && <AccountsScreen start={start} />}
          {screen === "Deudas" && <Debts register={setDraft} />}
          {screen === "Proyectos" && <Projects register={setDraft} go={setScreen} />}
          {screen === "Ajustes" && <SettingsScreen />}
        </main>
      </div>
      {draft && <TxDialog draft={draft} onClose={() => setDraft(null)} />}
    </SeaContext.Provider>
  );
}

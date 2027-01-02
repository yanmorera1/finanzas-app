import { useState, type DragEvent } from "react";
import { call, type Preview, type PreviewItem } from "../lib/api";
import { fullDate, money, moneyInput, parseMoney } from "../lib/format";
import { Card } from "../ui/charts";
import { MoneyInput } from "../ui/ui";
import { Icon } from "../ui/Icon";

export function ImportSheets() {
  const [preview, setPreview] = useState<Preview>();
  const [texts, setTexts] = useState<string[]>([]);
  const [message, setMessage] = useState<{ bad: boolean; text: string }>();
  const [busy, setBusy] = useState(false);

  const read = async (list: FileList | null) => {
    if (!list?.length) return;
    setMessage(undefined);
    try {
      const files = await Promise.all([...list].map(async (f) => ({ name: f.name, text: await f.text() })));
      const p = await call<Preview>("import_preview", { files });
      const problems = [
        p.missing.length > 0 && `Faltan estas hojas: ${p.missing.join(", ")}. Suelta los seis CSV juntos.`,
        p.unknown_files.length > 0 && `No reconozco: ${p.unknown_files.join(", ")}.`,
      ].filter(Boolean);
      if (problems.length) setMessage({ bad: true, text: problems.join(" ") });
      setPreview(p.missing.length ? undefined : p);
      setTexts(p.items.map((i) => (i.percent ? String(i.value / 100).replace(".", ",") : moneyInput(i.value))));
    } catch (e) {
      setPreview(undefined);
      setMessage({ bad: true, text: String(e) });
    }
  };
  const save = async () => {
    if (!preview) return;
    setBusy(true);
    try {
      const items = preview.items.map((item, n) => {
        const value = item.percent ? Math.round(Number(texts[n].replace(",", ".")) * 100) : parseMoney(texts[n]);
        if (item.include && (value === null || Number.isNaN(value))) throw new Error(`Revisa el valor de «${item.name}»`);
        return { ...item, value: value || 0 };
      });
      await call("import_commit", { preview: { ...preview, items } });
      setPreview(undefined);
      setMessage({ bad: false, text: "Hojas importadas. Ya puedes ver el Resumen." });
    } catch (e) {
      setMessage({ bad: true, text: e instanceof Error ? e.message : String(e) });
    } finally {
      setBusy(false);
    }
  };
  const drop = (e: DragEvent) => {
    e.preventDefault();
    void read(e.dataTransfer.files);
  };
  const setItem = (n: number, patch: Partial<PreviewItem>) =>
    setPreview((p) => p && { ...p, items: p.items.map((i, k) => (k === n ? { ...i, ...patch } : i)) });

  return (
    <Card title="Importar hojas">
      <label className="drop" onDragOver={(e) => e.preventDefault()} onDrop={drop}>
        <input type="file" accept=".csv,text/csv" multiple aria-label="Elegir CSV"
          onChange={(e) => { void read(e.target.files).then(() => { e.target.value = ""; }); }} />
        <span>Suelta aquí los CSV de tus hojas, o haz clic para elegirlos</span>
        <small>Presupuestos, Tablas, Creditos, Tabla con propuestas, Ahorros y Ahorros Cuenta AFC</small>
      </label>
      {message && <p className={message.bad ? "error" : "ok"} role="status">{message.text}</p>}
      {preview && (
        <div className="preview">
          <h3>Totales</h3>
          <table>
            <thead><tr><th>Dato</th><th>En la hoja</th><th>Leído</th><th>Resultado</th></tr></thead>
            <tbody>
              {preview.checks.map((c) => (
                <tr key={c.label}>
                  <td>{c.label}</td><td className="num">{money(c.sheet)}</td><td className="num">{money(c.read)}</td>
                  <td className={c.sheet === c.read ? "good" : "bad"}>{c.sheet === c.read ? "Coincide" : "No coincide"}</td>
                </tr>
              ))}
            </tbody>
          </table>
          <h3>Presupuesto mensual</h3>
          {preview.items.map((i, n) => (
            <div className={`preview-item${i.include ? "" : " off"}`} key={`${i.side}${i.name}`}>
              <label className="check">
                <input type="checkbox" checked={i.include} onChange={(e) => setItem(n, { include: e.target.checked })} />
                {i.name}
              </label>
              <small>{i.note ?? (i.side === "income" ? "Ingreso" : i.side === "deduction" ? "Descuento" : i.category !== i.name ? i.category : "")}</small>
              {i.percent
                ? <span className="percent-input"><input aria-label={i.name} inputMode="decimal" value={texts[n]} onChange={(e) => setTexts(texts.map((t, k) => (k === n ? e.target.value : t)))} /> %</span>
                : <MoneyInput label={i.name} value={texts[n]} onChange={(v) => setTexts(texts.map((t, k) => (k === n ? v : t)))} />}
            </div>
          ))}
          <h3>Deudas y proyecto</h3>
          <label className="check">
            <input type="checkbox" checked={preview.include_debts} onChange={(e) => setPreview({ ...preview, include_debts: e.target.checked })} />
            Saldos de hoy: {preview.debts.map((d) => `${d.name} ${money(d.balance)}`).join(", ")}
          </label>
          {preview.goal && (
            <label className="check">
              <input type="checkbox" checked={preview.include_goal} onChange={(e) => setPreview({ ...preview, include_goal: e.target.checked })} />
              Plan del proyecto: {money(preview.goal.total)}, {preview.goal.installments.length} pagos y {preview.goal.savings.length} ahorros
              {preview.goal.closing_date && `, para el ${fullDate(preview.goal.closing_date)}`}
            </label>
          )}
          {!preview.include_goal && <p className="hint">Lo que ya está en la app se conserva, salvo que lo marques.</p>}
          <div className="actions">
            <span className="spacer" />
            <button onClick={() => setPreview(undefined)}>Cancelar</button>
            <button className="primary" disabled={busy} onClick={save}><Icon name="check" />Guardar en la app</button>
          </div>
        </div>
      )}
    </Card>
  );
}

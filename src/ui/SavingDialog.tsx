import { useState } from "react";
import { call, useData, type Project, type Saving, type Savings } from "../lib/api";
import { moneyInput, parseMoney, parseRate, rateInput, today } from "../lib/format";
import { Dialog, Field, Form, MoneyInput } from "./ui";
import { Icon } from "./Icon";

export const SOURCES: Record<string, string> = { afc: "AFC", cesantias: "Cesantías", cdt: "CDT", prima: "Prima", other: "Otro" };

export const newSaving = (goal_id: number | null, source = "other"): Saving => ({
  id: null, goal_id, label: "", source, amount: 0, saved: true, available_from: null, rate_ea: null, opened_on: null, box_id: null,
});

export function SavingDialog({ saving, onClose }: { saving: Saving; onClose: () => void }) {
  const [s, setS] = useState(saving);
  const [text, setText] = useState(saving.amount ? moneyInput(saving.amount) : "");
  const [rate, setRate] = useState(rateInput(saving.rate_ea));
  const boxes = useData<Savings>("savings", { date: today() })?.boxes ?? [];
  const projects = useData<Project[]>("projects") ?? [];
  const [confirming, setConfirming] = useState(false);
  const cdt = s.source === "cdt";
  const save = async () => {
    await call("saving_save", {
      saving: { ...s, amount: parseMoney(text) ?? 0, ...(cdt ? { rate_ea: parseRate(rate) } : { rate_ea: null, opened_on: null, box_id: null }) },
    });
    onClose();
  };
  const remove = async () => {
    if (!confirming) return setConfirming(true);
    await call("saving_delete", { id: s.id });
    onClose();
  };
  return (
    <Dialog title={s.id ? "Editar ahorro" : "Agregar ahorro"} onClose={onClose}>
      <Form submit={save} action="Guardar" onCancel={onClose}
        extra={s.id && <button type="button" className="danger" onClick={remove}><Icon name="trash" />{confirming ? "Confirmar: eliminar" : "Eliminar"}</button>}>
        <Field label="Nombre"><input value={s.label} onChange={(e) => setS({ ...s, label: e.target.value })} autoFocus /></Field>
        <div className="row">
          <Field label="Monto"><MoneyInput value={text} onChange={setText} /></Field>
          <Field label="Origen">
            <select value={s.source} onChange={(e) => setS({ ...s, source: e.target.value })}>
              {Object.entries(SOURCES).map(([k, n]) => <option key={k} value={k}>{n}</option>)}
            </select>
          </Field>
        </div>
        {cdt ? (
          <>
            <div className="row">
              <Field label="Abierto el"><input type="date" value={s.opened_on ?? ""} onChange={(e) => setS({ ...s, opened_on: e.target.value || null })} /></Field>
              <Field label="Vence el"><input type="date" value={s.available_from ?? ""} onChange={(e) => setS({ ...s, available_from: e.target.value || null })} /></Field>
            </div>
            <div className="row">
              <Field label="Tasa efectiva anual (%)"><input inputMode="decimal" value={rate} onChange={(e) => setRate(e.target.value)} /></Field>
              <Field label="Cajita">
                <select value={s.box_id ?? ""} onChange={(e) => setS({ ...s, box_id: Number(e.target.value) || null })}>
                  <option value="">Ninguna</option>
                  {boxes.map((b) => <option key={b.id} value={b.id}>{b.name}</option>)}
                </select>
              </Field>
            </div>
            <p className="hint">Si está en una cajita, al vencer su plata y lo que rindió vuelven a ella.</p>
          </>
        ) : (
          <Field label="Disponible desde (opcional)">
            <input type="date" value={s.available_from ?? ""} onChange={(e) => setS({ ...s, available_from: e.target.value || null })} />
          </Field>
        )}
        {projects.length > 0 && (
          <Field label="Proyecto">
            <select value={s.goal_id ?? ""} onChange={(e) => setS({ ...s, goal_id: Number(e.target.value) || null })}>
              <option value="">Ninguno</option>
              {projects.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
            </select>
          </Field>
        )}
        <label className="check"><input type="checkbox" checked={s.saved} onChange={(e) => setS({ ...s, saved: e.target.checked })} />Ya está ahorrado</label>
      </Form>
    </Dialog>
  );
}

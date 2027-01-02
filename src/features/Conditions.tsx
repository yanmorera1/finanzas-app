import { useState } from "react";
import { call, useData, type Category, type Condition, type Debt } from "../lib/api";
import { money, moneyInput, parseMoney } from "../lib/format";
import { Card } from "../ui/charts";
import { CategorySelect, Dialog, Field, Form, MoneyInput } from "../ui/ui";
import { Icon } from "../ui/Icon";

const METRICS: Record<string, string> = {
  available: "El disponible del mes",
  category_pct: "El porcentaje usado de una categoría",
  category_spent: "Lo gastado en una categoría",
  debt_balance: "El saldo de una deuda",
  savings_gap: "Lo que falta por aportar a los proyectos",
  income: "El ingreso recibido en el mes",
};
const OPS: Record<string, string> = { "<": "baja de", ">=": "llega a", ">": "pasa de", "<=": "baja hasta" };

const blank: Condition = {
  id: null, name: "", metric: "available", category_id: null, debt_id: null, op: "<", value: 0, action: "notify", message: null, enabled: true,
};

export function Conditions({ categories }: { categories: Category[] }) {
  const conditions = useData<Condition[]>("conditions");
  const debts = useData<Debt[]>("debts");
  const [editing, setEditing] = useState<Condition>();
  if (!conditions || !debts) return null;
  const describe = (c: Condition) => {
    const subject = c.metric === "category_pct" || c.metric === "category_spent"
      ? categories.find((x) => x.id === c.category_id)?.name ?? "Cualquier categoría"
      : c.metric === "debt_balance" ? `Saldo de ${debts.find((d) => d.id === c.debt_id)?.name ?? "todas las deudas"}` : METRICS[c.metric];
    return `${subject} ${OPS[c.op]} ${c.metric === "category_pct" ? `${c.value} %` : money(c.value)}`;
  };
  return (
    <Card title="Avisos" action={<button onClick={() => setEditing(blank)}><Icon name="plus" />Agregar aviso</button>}>
      {conditions.map((c) => (
        <div className="condition" key={c.id}>
          <input type="checkbox" checked={c.enabled} aria-label={`Activar ${c.name}`}
            onChange={(e) => void call("condition_save", { condition: { ...c, enabled: e.target.checked } })} />
          <button className="value-row tall" onClick={() => setEditing(c)}><span>{c.name}</span><small>{describe(c)}</small></button>
        </div>
      ))}
      {editing && <ConditionDialog condition={editing} categories={categories} debts={debts} onClose={() => setEditing(undefined)} />}
    </Card>
  );
}

function ConditionDialog({ condition, categories, debts, onClose }: {
  condition: Condition; categories: Category[]; debts: Debt[]; onClose: () => void;
}) {
  const [c, setC] = useState(condition);
  const isPct = c.metric === "category_pct";
  const [text, setText] = useState(!condition.value ? "" : isPct ? String(condition.value) : moneyInput(condition.value));
  const set = (patch: Partial<Condition>) => setC({ ...c, ...patch });
  const save = async () => {
    const value = isPct ? Number(text) : parseMoney(text);
    if (value === null || !text || !Number.isInteger(value)) throw new Error("Escribe el límite");
    await call("condition_save", { condition: { ...c, value } });
    onClose();
  };
  const remove = async () => {
    await call("condition_delete", { id: c.id });
    onClose();
  };
  return (
    <Dialog title={c.id ? "Editar aviso" : "Agregar aviso"} onClose={onClose}>
      <Form submit={save} action="Guardar" onCancel={onClose}
        extra={c.id && <button type="button" className="danger" onClick={remove}><Icon name="trash" />Eliminar</button>}>
        <Field label="Nombre"><input value={c.name} onChange={(e) => set({ name: e.target.value })} autoFocus /></Field>
        <Field label="Cuando">
          <select value={c.metric} onChange={(e) => { set({ metric: e.target.value, category_id: null, debt_id: null }); setText(""); }}>
            {Object.entries(METRICS).map(([k, name]) => <option key={k} value={k}>{name}</option>)}
          </select>
        </Field>
        {(isPct || c.metric === "category_spent") && (
          <Field label="Categoría">
            <CategorySelect categories={categories} value={c.category_id} onChange={(id) => set({ category_id: id })} topOnly
              empty={isPct ? "Cualquier categoría" : "Elige una"} />
          </Field>
        )}
        {c.metric === "debt_balance" && (
          <Field label="Deuda">
            <select value={c.debt_id ?? ""} onChange={(e) => set({ debt_id: e.target.value ? Number(e.target.value) : null })}>
              <option value="">Todas juntas</option>
              {debts.map((d) => <option key={d.id} value={d.id}>{d.name}</option>)}
            </select>
          </Field>
        )}
        <div className="row">
          <Field label="Condición">
            <select value={c.op} onChange={(e) => set({ op: e.target.value })}>
              {Object.entries(OPS).map(([k, name]) => <option key={k} value={k}>{name}</option>)}
            </select>
          </Field>
          <Field label={isPct ? "Límite (%)" : "Límite"}>
            {isPct ? <input inputMode="numeric" value={text} onChange={(e) => setText(e.target.value.replace(/\D/g, ""))} />
              : <MoneyInput value={text} onChange={setText} />}
          </Field>
        </div>
        <Field label="Mensaje (opcional)" hint="Si lo dejas vacío, el aviso dice la cifra del momento.">
          <input value={c.message ?? ""} onChange={(e) => set({ message: e.target.value || null })} />
        </Field>
        <label className="check">
          <input type="checkbox" checked={c.action === "suggest"} onChange={(e) => set({ action: e.target.checked ? "suggest" : "notify" })} />
          Mostrar como sugerencia
        </label>
      </Form>
    </Dialog>
  );
}

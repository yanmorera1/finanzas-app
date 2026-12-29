-- Plata ya apartada para cada concepto del presupuesto. El monto se guarda porque el concepto puede cambiar después.
CREATE TABLE plan_assignments (
  item_id INTEGER NOT NULL REFERENCES plan_items(id) ON DELETE CASCADE,
  month TEXT NOT NULL, amount INTEGER NOT NULL, PRIMARY KEY (item_id, month)
);

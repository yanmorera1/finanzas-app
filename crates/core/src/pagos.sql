-- Calendario de pagos. El valor sale del concepto del presupuesto; una tarjeta no tiene valor fijo.
CREATE TABLE bills (
  id INTEGER PRIMARY KEY, name TEXT NOT NULL,
  plan_name TEXT, debt_name TEXT,             -- con qué se enlaza al importar las hojas
  plan_item_id INTEGER REFERENCES plan_items(id) ON DELETE SET NULL,
  debt_id INTEGER REFERENCES debts(id) ON DELETE SET NULL,
  account_id INTEGER REFERENCES accounts(id) ON DELETE SET NULL,   -- con qué se paga
  due_day INTEGER NOT NULL CHECK (due_day BETWEEN 1 AND 31),
  every INTEGER NOT NULL DEFAULT 1 CHECK (every BETWEEN 1 AND 12), -- cada cuántos meses
  first_month TEXT NOT NULL,
  mail_from TEXT, mail_subject TEXT, mail_text TEXT,
  mail_amount INTEGER NOT NULL DEFAULT 0,     -- 1 = además el monto debe parecerse al esperado
  hint TEXT, active INTEGER NOT NULL DEFAULT 1
);
CREATE TABLE bill_payments (
  id INTEGER PRIMARY KEY, bill_id INTEGER NOT NULL REFERENCES bills(id) ON DELETE CASCADE,
  period TEXT NOT NULL, paid_on TEXT NOT NULL, amount INTEGER,
  transaction_id INTEGER UNIQUE REFERENCES transactions(id) ON DELETE CASCADE,
  message_id TEXT UNIQUE
);
CREATE INDEX bill_period ON bill_payments(bill_id, period);
-- Mes del presupuesto cuando un recibo se paga en un mes distinto al suyo. NULL = el de la fecha.
ALTER TABLE transactions ADD COLUMN budget_month TEXT;
INSERT INTO settings VALUES ('start_month', strftime('%Y-%m', 'now', '-5 hours')), ('mail_hour', '20')
  ON CONFLICT (key) DO NOTHING;

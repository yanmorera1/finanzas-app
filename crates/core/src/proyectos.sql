-- Proyectos personales. Lo que era el único plan, el del apartamento, pasa a ser el primero.
ALTER TABLE goals ADD COLUMN kind TEXT NOT NULL DEFAULT 'other' CHECK (kind IN ('home','other'));
ALTER TABLE goals ADD COLUMN saves INTEGER NOT NULL DEFAULT 1;     -- 1 = junta ahorros
ALTER TABLE goals ADD COLUMN fee INTEGER NOT NULL DEFAULT 0;       -- 1 = tiene plan de pagos, como una cuota inicial
ALTER TABLE goals ADD COLUMN debt_id INTEGER REFERENCES debts(id) ON DELETE SET NULL;
ALTER TABLE goals ADD COLUMN category_id INTEGER REFERENCES categories(id);  -- sus gastos cubren el plan de pagos
UPDATE goals SET kind = 'home', fee = 1,
  category_id = (SELECT id FROM categories WHERE kind = 'goal' AND parent_id IS NULL ORDER BY id LIMIT 1);
-- Venía de fábrica: sin un proyecto que la use, sobra.
DELETE FROM categories WHERE kind = 'goal' AND name = 'Cuota apartamento'
  AND id NOT IN (SELECT category_id FROM goals WHERE category_id IS NOT NULL)
  AND NOT EXISTS (SELECT 1 FROM transactions t WHERE t.category_id = categories.id)
  AND NOT EXISTS (SELECT 1 FROM plan_items i WHERE i.category_id = categories.id)
  AND NOT EXISTS (SELECT 1 FROM rules r WHERE r.set_category_id = categories.id)
  AND NOT EXISTS (SELECT 1 FROM conditions c WHERE c.category_id = categories.id)
  AND NOT EXISTS (SELECT 1 FROM categories s WHERE s.parent_id = categories.id);

-- Un ahorro puede no ser de ningún proyecto.
CREATE TABLE savings_new (
  id INTEGER PRIMARY KEY, goal_id INTEGER REFERENCES goals(id) ON DELETE SET NULL,
  label TEXT NOT NULL, source TEXT NOT NULL CHECK (source IN ('afc','cesantias','cdt','prima','other')),
  amount INTEGER NOT NULL, saved INTEGER NOT NULL DEFAULT 0,
  available_from TEXT, account_id INTEGER REFERENCES accounts(id),
  rate_ea REAL, opened_on TEXT, box_id INTEGER REFERENCES boxes(id) ON DELETE SET NULL
);
INSERT INTO savings_new SELECT id, goal_id, label, source, amount, saved, available_from, account_id, rate_ea, opened_on, box_id FROM goal_savings;
DROP TABLE goal_savings;
ALTER TABLE savings_new RENAME TO goal_savings;

-- De qué bancos se leen los avisos y a qué cuentas van.
CREATE TABLE banks (
  id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE,
  senders TEXT NOT NULL,                      -- direcciones o dominios, separados por comas
  account_id INTEGER REFERENCES accounts(id) ON DELETE SET NULL,  -- NULL = la cuenta de ahorros principal
  card_id INTEGER REFERENCES accounts(id) ON DELETE SET NULL,     -- NULL = la tarjeta que empieza por su nombre
  active INTEGER NOT NULL DEFAULT 0
);
INSERT INTO banks (name, senders, active) VALUES
  ('Nu', 'nu@nu.com.co', 1),
  ('PSE', 'serviciopse@achcolombia.com.co', 1),
  ('Rappi', 'noreply@rappicard.co, noreply@rappipay.co', 1),
  ('Lulo', 'notificaciones@lulobank.com', 1),
  ('Davivienda', 'banco_davivienda@davivienda.com, pagosenlinea@davivienda.com', 1),
  ('Bancolombia', 'notificacionesbancolombia.com, bancolombia.com.co', 0),
  ('Nequi', 'nequi.com.co', 0),
  ('Daviplata', 'daviplata.com', 0),
  ('BBVA', 'bbva.com.co, bbva.com', 0),
  ('Banco de Bogotá', 'bancodebogota.com.co, bancodebogota.net', 0);

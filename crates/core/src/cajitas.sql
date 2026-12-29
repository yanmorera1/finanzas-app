-- La cuenta de ahorros se reparte en cajitas y su suma es el saldo. `main` es la plata que no está en ninguna.
CREATE TABLE boxes (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE, main INTEGER NOT NULL DEFAULT 0);
CREATE UNIQUE INDEX one_main_box ON boxes(main) WHERE main = 1;
INSERT INTO boxes (name, main) VALUES ('Fuera de cajitas', 1);
CREATE TABLE box_rates (                      -- 0.09 = 9 % EA desde esa fecha
  box_id INTEGER NOT NULL REFERENCES boxes(id) ON DELETE CASCADE,
  date TEXT NOT NULL, rate_ea REAL NOT NULL, PRIMARY KEY (box_id, date)
);
CREATE TABLE box_snapshots (                  -- saldo real al terminar ese día
  box_id INTEGER NOT NULL REFERENCES boxes(id) ON DELETE CASCADE,
  date TEXT NOT NULL, balance INTEGER NOT NULL, PRIMARY KEY (box_id, date)
);
INSERT INTO box_snapshots
  SELECT b.id, s.date, s.balance FROM account_snapshots s, boxes b
  WHERE s.account_id = (SELECT id FROM accounts WHERE active = 1 ORDER BY type <> 'savings', id LIMIT 1);
DROP TABLE account_snapshots;
ALTER TABLE plan_items ADD COLUMN box_id INTEGER REFERENCES boxes(id) ON DELETE SET NULL;
-- Qué día se apartó la plata, para saber desde cuándo está en su cajita.
ALTER TABLE plan_assignments ADD COLUMN date TEXT;
UPDATE plan_assignments SET date = date('now', '-5 hours');

-- Un CDT puede estar dentro de una cajita: al vencer, su plata vuelve a ella.
ALTER TABLE goal_savings ADD COLUMN rate_ea REAL;
ALTER TABLE goal_savings ADD COLUMN opened_on TEXT;
ALTER TABLE goal_savings ADD COLUMN box_id INTEGER REFERENCES boxes(id) ON DELETE SET NULL;

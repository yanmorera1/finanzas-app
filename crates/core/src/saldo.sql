-- Saldo que la persona confirma de su cuenta al terminar un día. De ahí se suman o restan los movimientos.
CREATE TABLE account_snapshots (
  account_id INTEGER NOT NULL REFERENCES accounts(id), date TEXT NOT NULL,
  balance INTEGER NOT NULL, PRIMARY KEY (account_id, date)
);
-- Una foto por mes. Los ahorros no guardan desde cuándo existen, así que no se puede reconstruir después.
CREATE TABLE wealth_months (
  month TEXT PRIMARY KEY, saved INTEGER NOT NULL, paid INTEGER NOT NULL, debt INTEGER NOT NULL
);
ALTER TABLE bills ADD COLUMN account_name TEXT;  -- con qué cuenta se enlaza al importar las hojas

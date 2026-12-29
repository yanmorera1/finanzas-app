-- Dinero en centavos (INTEGER). Fechas ISO en hora de Bogotá. Mes = 'YYYY-MM'.

-- 1. Base
CREATE TABLE accounts (
  id INTEGER PRIMARY KEY, name TEXT NOT NULL, institution TEXT,
  type TEXT NOT NULL CHECK (type IN ('cash','savings','afc','cdt','credit_card','loan','other')),
  last4 TEXT, active INTEGER NOT NULL DEFAULT 1
);
CREATE TABLE categories (
  id INTEGER PRIMARY KEY, parent_id INTEGER REFERENCES categories(id),
  name TEXT NOT NULL, kind TEXT NOT NULL CHECK (kind IN ('income','expense','debt','goal')),
  fixed INTEGER NOT NULL DEFAULT 0,          -- 1 = compromiso que se reserva
  sort INTEGER NOT NULL DEFAULT 0, UNIQUE (parent_id, name)
);
CREATE TABLE payslips (                       -- desprendibles de Siigo
  id INTEGER PRIMARY KEY, period TEXT NOT NULL,
  type TEXT NOT NULL CHECK (type IN ('salary','prima','other')),
  base_salary INTEGER NOT NULL, net INTEGER NOT NULL,
  email_id TEXT REFERENCES emails(message_id), UNIQUE (period, type)
);
CREATE TABLE payslip_items (
  payslip_id INTEGER NOT NULL REFERENCES payslips(id) ON DELETE CASCADE,
  side TEXT NOT NULL CHECK (side IN ('earning','deduction')),
  concept TEXT NOT NULL, amount INTEGER NOT NULL, PRIMARY KEY (payslip_id, side, concept)
);
CREATE TABLE plan_items (                     -- ingresos, descuentos, gastos y aportes
  id INTEGER PRIMARY KEY, name TEXT NOT NULL,
  side TEXT NOT NULL CHECK (side IN ('income','deduction','expense','saving')),
  category_id INTEGER REFERENCES categories(id),
  unit TEXT NOT NULL DEFAULT 'cop' CHECK (unit IN ('cop','percent')),
  base_item_id INTEGER REFERENCES plan_items(id),       -- sobre qué se aplica el porcentaje
  stable INTEGER NOT NULL DEFAULT 0,          -- 1 = casi no cambia (arriendo)
  contributes INTEGER NOT NULL DEFAULT 0,     -- 1 = ingreso que suma a la base de salud y pensión
  CHECK ((unit = 'percent') = (base_item_id IS NOT NULL)), UNIQUE (side, name)
);
CREATE TABLE plan_values (                    -- cada cambio agrega una vigencia
  item_id INTEGER NOT NULL REFERENCES plan_items(id),
  valid_from TEXT NOT NULL, valid_to TEXT,    -- NULL = hasta nuevo aviso
  one_off INTEGER NOT NULL DEFAULT 0,         -- 1 = excepción; gana sobre el valor general
  value INTEGER NOT NULL CHECK (value >= 0),  -- centavos, o centésimas de punto (5,5 % = 550)
  CHECK (valid_to IS NULL OR valid_to >= valid_from),
  PRIMARY KEY (item_id, valid_from, one_off)
);

-- 2. Movimientos
CREATE TABLE merchants (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE);
CREATE TABLE transactions (
  id INTEGER PRIMARY KEY, date TEXT NOT NULL, occurred_at TEXT,
  kind TEXT NOT NULL CHECK (kind IN ('expense','income','transfer','adjustment')),
  amount INTEGER NOT NULL,                    -- positivo; negativo solo en devoluciones/ajustes
  account_id INTEGER NOT NULL REFERENCES accounts(id),
  counter_account_id INTEGER REFERENCES accounts(id),   -- destino si es traslado
  category_id INTEGER REFERENCES categories(id),
  merchant_id INTEGER REFERENCES merchants(id), note TEXT,
  status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending','confirmed','ignored')),
  created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX tx_date ON transactions(date);
CREATE INDEX tx_match ON transactions(amount, date);
CREATE INDEX tx_pending ON transactions(status) WHERE status = 'pending';

-- 3. Deudas
CREATE TABLE debts (
  id INTEGER PRIMARY KEY, account_id INTEGER NOT NULL UNIQUE REFERENCES accounts(id),
  credit_limit INTEGER, rate_ea REAL,         -- 0.2 = 20 % EA
  plan_item_id INTEGER REFERENCES plan_items(id),       -- su valor vigente es la cuota
  due_day INTEGER CHECK (due_day BETWEEN 1 AND 31)
);
CREATE TABLE debt_snapshots (
  debt_id INTEGER NOT NULL REFERENCES debts(id), date TEXT NOT NULL,
  balance INTEGER NOT NULL, source TEXT NOT NULL, PRIMARY KEY (debt_id, date)
);
CREATE TABLE debt_payments (                  -- desglose según extracto
  transaction_id INTEGER PRIMARY KEY REFERENCES transactions(id),
  debt_id INTEGER NOT NULL REFERENCES debts(id),
  principal INTEGER, interest INTEGER, insurance INTEGER
);

-- 4. Apartamento
CREATE TABLE goals (
  id INTEGER PRIMARY KEY, name TEXT NOT NULL, total INTEGER NOT NULL, closing_date TEXT
);
CREATE TABLE goal_installments (              -- "Tabla con propuestas"
  id INTEGER PRIMARY KEY, goal_id INTEGER NOT NULL REFERENCES goals(id),
  label TEXT NOT NULL, due_date TEXT NOT NULL,
  planned INTEGER NOT NULL,                   -- Planteado 3 (Actual)
  builder_planned INTEGER,                    -- Planteado 1 (Constructora)
  paid INTEGER NOT NULL DEFAULT 0, transaction_id INTEGER REFERENCES transactions(id)
);
CREATE TABLE goal_savings (                   -- "Ahorros" y "Ahorros Cuenta AFC"
  id INTEGER PRIMARY KEY, goal_id INTEGER NOT NULL REFERENCES goals(id),
  label TEXT NOT NULL, source TEXT NOT NULL CHECK (source IN ('afc','cesantias','cdt','prima','other')),
  amount INTEGER NOT NULL, saved INTEGER NOT NULL DEFAULT 0,
  available_from TEXT,                        -- vencimiento del CDT
  account_id INTEGER REFERENCES accounts(id)
);

-- 5. Automatización
CREATE TABLE rules (
  id INTEGER PRIMARY KEY, pattern TEXT NOT NULL,
  match TEXT NOT NULL DEFAULT 'contains' CHECK (match IN ('exact','contains','regex')),
  account_id INTEGER REFERENCES accounts(id), min_amount INTEGER, max_amount INTEGER,
  set_kind TEXT, set_category_id INTEGER REFERENCES categories(id),
  set_counter_account_id INTEGER REFERENCES accounts(id),
  priority INTEGER NOT NULL DEFAULT 100, enabled INTEGER NOT NULL DEFAULT 1
);
CREATE TABLE emails (                         -- no guarda el cuerpo
  message_id TEXT PRIMARY KEY, sender TEXT NOT NULL, received_at TEXT NOT NULL,
  template TEXT, template_version INTEGER,
  status TEXT NOT NULL CHECK (status IN ('parsed','skipped','failed')), error TEXT
);
CREATE TABLE statements (
  id INTEGER PRIMARY KEY, sha256 TEXT NOT NULL UNIQUE, account_id INTEGER REFERENCES accounts(id),
  period TEXT, imported_at TEXT NOT NULL, added INTEGER, matched INTEGER
);
CREATE TABLE transaction_sources (            -- varias fuentes, un solo movimiento
  id INTEGER PRIMARY KEY, transaction_id INTEGER NOT NULL REFERENCES transactions(id) ON DELETE CASCADE,
  email_id TEXT REFERENCES emails(message_id), statement_id INTEGER REFERENCES statements(id),
  statement_row INTEGER, raw_merchant TEXT,
  UNIQUE (statement_id, statement_row)
);
CREATE TABLE transaction_refs (               -- llaves fuertes contra duplicados
  issuer TEXT NOT NULL, ref_type TEXT NOT NULL, ref TEXT NOT NULL,   -- ('ach','cus','…')
  transaction_id INTEGER NOT NULL REFERENCES transactions(id) ON DELETE CASCADE,
  PRIMARY KEY (issuer, ref_type, ref)
);

-- 6. Condiciones y cambios hechos desde Claude o la app
CREATE TABLE conditions (
  id INTEGER PRIMARY KEY, name TEXT NOT NULL,
  metric TEXT NOT NULL CHECK (metric IN
    ('available','category_pct','category_spent','debt_balance','savings_gap','income')),
  category_id INTEGER REFERENCES categories(id), debt_id INTEGER REFERENCES debts(id),
  op TEXT NOT NULL CHECK (op IN ('<','<=','>','>=')), value INTEGER NOT NULL,
  action TEXT NOT NULL CHECK (action IN ('notify','suggest')),
  message TEXT, enabled INTEGER NOT NULL DEFAULT 1
);
CREATE TABLE changes (
  id TEXT PRIMARY KEY, created_at TEXT NOT NULL, origin TEXT NOT NULL CHECK (origin IN ('app','mcp')),
  status TEXT NOT NULL CHECK (status IN ('proposed','applied','undone','expired')),
  summary TEXT NOT NULL, before_json TEXT NOT NULL, after_json TEXT NOT NULL, applied_at TEXT
);
CREATE TABLE condition_fires (                -- un aviso por mes y categoría
  condition_id INTEGER NOT NULL REFERENCES conditions(id) ON DELETE CASCADE,
  month TEXT NOT NULL, subject TEXT NOT NULL DEFAULT '',
  PRIMARY KEY (condition_id, month, subject)
);
CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);

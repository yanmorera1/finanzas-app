-- 1 = la app calcula el valor; `value` no cuenta.
ALTER TABLE plan_values ADD COLUMN auto INTEGER NOT NULL DEFAULT 0;

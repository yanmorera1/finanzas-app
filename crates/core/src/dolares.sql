-- 1 = el correo trae el cobro en dólares y se pasa a pesos con la TRM.
ALTER TABLE bills ADD COLUMN mail_usd INTEGER NOT NULL DEFAULT 0;

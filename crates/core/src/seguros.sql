-- La parte de la cuota de un crédito que no paga la deuda: seguro y otros cargos.
ALTER TABLE debts ADD COLUMN charges INTEGER NOT NULL DEFAULT 0;
ALTER TABLE debts ADD COLUMN charges_estimated INTEGER NOT NULL DEFAULT 0;

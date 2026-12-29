-- Calendario de ejemplo para las pruebas. La app empieza sin pagos.
UPDATE settings SET value = '2027-01' WHERE key = 'start_month';
INSERT INTO bills (name, plan_name, debt_name, due_day, every, first_month, mail_from, mail_subject, mail_text, mail_amount, hint) VALUES
  ('Arriendo','Arriendo',NULL,1,1,'2027-01','nu@nu.com.co','Tu dinero ya va en camino',NULL,1,'Nu: «Tu dinero ya va en camino», por el valor del arriendo'),
  ('TC Davivienda',NULL,'Davivienda',3,1,'2027-01',NULL,NULL,NULL,0,'Davivienda: «Pago exitoso» de Cartera Tarjeta Crédito'),
  ('Crédito Lulo','Lulo','Lulo Bank',8,1,'2027-01','nu@nu.com.co','Pagaste en LULO BANK',NULL,0,'Nu: «Pagaste en LULO BANK S A»'),
  ('Claude Pro','Claude',NULL,6,1,'2027-01','mail.anthropic.com','receipt','Claude',0,'Recibo de Anthropic en dólares, convertido a pesos con la TRM del día'),
  ('Acueducto','Agua',NULL,12,2,'2027-01','nu@nu.com.co','comprobante de pago de servicio','Acueducto',0,'Nu: comprobante de servicio a Acueducto de Bogotá'),
  ('Apple Music','Apple Music',NULL,7,1,'2027-01','email.apple.com','from Apple','Apple Music',0,'Apple: factura «Apple Music Individual»'),
  ('Luz','Luz',NULL,9,1,'2027-01','nu@nu.com.co','comprobante de pago de servicio','Enel',0,'Nu: comprobante de servicio a Enel Codensa'),
  -- El plan de pagos no empieza de cero: su historial sigue.
  ('Cuota del apartamento','Cuota apartamento',NULL,15,1,'2026-12','nu@nu.com.co','FIDUCIA DEL PROYECTO',NULL,0,'Nu: «Pagaste en FIDUCIA DEL PROYECTO»'),
  ('HBO Max','Mercadolibre (Max)',NULL,24,1,'2027-01','facturactscolombia@cen.biz','MercadoLibre','Valor',1,'Factura electrónica de Mercado Libre por el valor de HBO Max'),
  ('TC Rappi',NULL,'Rappi',30,1,'2027-01',NULL,NULL,NULL,0,'RappiCard: «Comprobante de pago»');
UPDATE bills SET mail_usd = 1 WHERE plan_name = 'Claude';
UPDATE bills SET account_name = 'Nu' WHERE plan_name IN ('Claude', 'Apple Music', 'Mercadolibre (Max)');
INSERT INTO boxes (name) VALUES ('Ahorro');
INSERT INTO box_rates SELECT id, '2026-12-20', 0.09 FROM boxes WHERE name = 'Ahorro';

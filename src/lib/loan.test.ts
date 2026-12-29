import { expect, test } from "vitest";
import { loanPlan, paymentFor } from "./loan";

test("abonar más acorta el crédito y baja los intereses", () => {
  const base = loanPlan(1_000_000_00, 100_000_00, 0.24)!;
  const more = loanPlan(1_000_000_00, 150_000_00, 0.24)!;
  // Los mismos meses que da la fórmula del núcleo: -ln(1 - b·r/c) / ln(1 + r).
  const r = 1.24 ** (1 / 12) - 1;
  expect(base.balances.length - 1).toBe(Math.ceil(-Math.log(1 - 10 * r) / Math.log(1 + r)));
  expect(more.balances.length).toBeLessThan(base.balances.length);
  expect(more.interest).toBeLessThan(base.interest);
  expect(base.balances.at(-1)).toBe(0);
});

test("una cuota que no cubre los intereses no termina nunca", () => {
  expect(loanPlan(1_000_000_00, 10_000_00, 0.24)).toBeNull();
});

test("un abono único o anual entra en su mes y baja los intereses", () => {
  const base = loanPlan(1_000_000_00, 100_000_00, 0.24)!;
  const once = loanPlan(1_000_000_00, 100_000_00, 0.24, { once: { amount: 200_000_00, at: 3 } })!;
  expect(once.balances.slice(0, 3)).toEqual(base.balances.slice(0, 3));
  expect(base.balances[3] - once.balances[3]).toBeCloseTo(200_000_00, 0);
  expect(once.interest).toBeLessThan(base.interest);
  // Sin intereses se ve claro: 24 meses de a 100, menos dos abonos de 300, en los meses 2 y 14.
  const yearly = loanPlan(2400, 100, 0, { yearly: { amount: 300, at: 2 } })!;
  expect(yearly.balances.length - 1).toBe(18);
  expect(yearly.balances[2]).toBe(1900);
});

test("un abono grande termina un crédito cuya cuota no cubre los intereses", () => {
  expect(loanPlan(1_000_000_00, 10_000_00, 0.24, { once: { amount: 900_000_00, at: 1 } })).not.toBeNull();
});

test("dice cuánto pagar para terminar en un plazo", () => {
  for (const [rate, months] of [[0.24, 12], [0.12, 60], [0, 10]]) {
    const pay = paymentFor(1_000_000_00, rate, months);
    expect(loanPlan(1_000_000_00, pay, rate)!.balances.length - 1).toBe(months);
    expect(loanPlan(1_000_000_00, pay - 100, rate)!.balances.length - 1).toBe(months + 1);
  }
});

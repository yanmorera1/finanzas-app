export interface LoanPlan { balances: number[]; interest: number }
/** Abonos a capital aparte de la cuota. `once` va en el mes `at`, contado desde 1; `yearly`, en ese y cada doce meses. */
export interface Extra { monthly?: number; once?: { amount: number; at: number }; yearly?: { amount: number; at: number } }

/** Más de cien años: en la práctica no termina. */
const MOST = 1200;
const monthly = (rateEa: number) => (1 + rateEa) ** (1 / 12) - 1;

/** Saldo mes a mes hasta cero, con la misma tasa mensual que usa el núcleo. `null` si así no se termina de pagar. */
export function loanPlan(balance: number, installment: number, rateEa: number, extra: Extra = {}): LoanPlan | null {
  const rate = monthly(rateEa);
  const plan: LoanPlan = { balances: [balance], interest: 0 };
  for (let left = balance, n = 1; left > 0; n++) {
    if (n > MOST) return null;
    const interest = left * rate;
    plan.interest += interest;
    const once = extra.once?.at === n ? extra.once.amount : 0;
    const yearly = extra.yearly && n >= extra.yearly.at && (n - extra.yearly.at) % 12 === 0 ? extra.yearly.amount : 0;
    left = Math.max(0, left + interest - installment - (extra.monthly ?? 0) - once - yearly);
    plan.balances.push(left);
  }
  return plan;
}

/** Cuánto hay que pagar cada mes para terminar en `months` meses. */
export function paymentFor(balance: number, rateEa: number, months: number): number {
  const rate = monthly(rateEa);
  return Math.ceil(rate ? (balance * rate) / (1 - (1 + rate) ** -months) : balance / months);
}

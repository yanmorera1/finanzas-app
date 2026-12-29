import type { Project } from "./api";

/** Lo que se paga antes del crédito. */
export const initialFee = (p: Project) => p.installments.reduce((sum, i) => sum + i.planned, 0);
export const paidPct = (p: Project) => (p.paid / Math.max(1, initialFee(p))) * 100;
/** Lo que ya debía estar pagado en esa fecha. */
export const owedBy = (p: Project, date: string) => p.installments.reduce((sum, i) => (i.due_date <= date ? sum + i.planned : sum), 0);
/** Con qué se cubre la cuota inicial: lo pagado, el ahorro que alcanza a tiempo y lo que falta. */
export function feeParts(p: Project) {
  const fee = initialFee(p);
  const paid = Math.min(p.paid, fee);
  const missing = p.saves ? Math.min(fee - paid, p.upcoming.reduce((sum, u) => sum + u.shortfall, 0)) : fee - paid;
  return { fee, paid, saved: fee - paid - missing, missing };
}

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useRef, useState } from "react";

// Los montos llegan y salen en centavos. Los tipos siguen a `crates/core`.
export type Side = "income" | "deduction" | "expense";
export interface SubLine { category_id: number; name: string; budget: number; spent: number }
export interface CategoryLine extends SubLine { kind: string; fixed: boolean; pct: number | null; subs: SubLine[] }
export interface Commitment { category_id: number; name: string; amount: number; due_date: string | null }
export interface Summary {
  month: string; income: number; income_estimated: boolean; income_received: number; spent: number;
  committed: number; available: number; budget: number; categories: CategoryLine[]; uncategorized: number;
  commitments: Commitment[]; pending_count: number;
}
export interface PlanLine {
  item_id: number; name: string; side: Side; category_id: number | null; unit: "cop" | "percent";
  value: number; amount: number; valid_from: string; one_off: boolean; auto: boolean; stable: boolean; assigned: number | null; card: string | null;
}
export interface MonthPlan {
  month: string; lines: PlanLine[]; gross: number; deductions: number; net: number; expenses: number; free: number;
}
export interface PlanValue { valid_from: string; valid_to: string | null; one_off: boolean; value: number; auto: boolean }
export type PlanChange =
  | { op: "set_value"; item_id: number; value: number; from: string; only_month: boolean }
  | { op: "add_item"; name: string; side: Side; parent_id: number | null; value: number; from: string }
  | { op: "end_item"; item_id: number; last: string };
export interface Change { id: string; created_at: string; origin: string; status: "applied" | "undone"; summary: string }
export interface Drift { item_id: number; name: string; current: number; suggested: number }
export type TxKind = "expense" | "income" | "transfer";
export interface TxInput {
  date: string; kind: TxKind; amount: number; account_id: number; counter_account_id: number | null;
  category_id: number | null; merchant: string | null; note: string | null;
}
export interface Tx extends TxInput {
  id: number; account: string; account_type: string; counter_account: string | null; counter_account_type: string | null; category: string | null; status: string;
}
export interface Pending { tx: Tx; suggestions: { category_id: number; name: string; reason: string }[] }
export interface Rule { id: number; merchant: string; category: string }
export interface Account { id: number; name: string; type: string }
export interface Category { id: number; parent_id: number | null; name: string; kind: string }
export interface Debt {
  id: number; account_id: number; name: string; type: "loan" | "credit_card"; balance: number; balance_date: string | null;
  credit_limit: number | null; rate_ea: number | null; item_id: number | null; category_id: number | null;
  installment: number | null; charges: number; charges_estimated: boolean; due_day: number | null; month_interest: number | null; months_left: number | null; payoff: string | null;
}
export interface Installment { id: number; label: string; due_date: string; planned: number; paid: number; paid_before: number }
export interface Saving {
  id: number | null; goal_id: number | null; label: string; source: string; amount: number; saved: boolean; available_from: string | null;
  rate_ea: number | null; opened_on: string | null; box_id: number | null;
}
export interface BoxState {
  id: number; name: string; main: boolean; rate_ea: number | null; items: { item_id: number; name: string }[]; expected: number | null; balance: number | null;
  start: number; income: number; assigned: number; spent: number; yields: number; cdt: number;
}
export interface Cdt { saving: Saving; matured: boolean; earned: number | null; at_maturity: number | null }
export interface Check { date: string; expected: number; real: number; boxes: { name: string; expected: number; real: number }[] }
export interface Savings {
  account: string; date: string; confirmed: string | null; balance: number | null; boxes: BoxState[]; cdts: Cdt[]; checks: Check[];
}
export interface Upcoming { date: string; labels: string[]; amount: number; available: number; shortfall: number }
export interface Project {
  id: number; name: string; kind: "home" | "other"; total: number; closing_date: string | null; saves: boolean; fee: boolean;
  debt_id: number | null; category_id: number | null; paid: number; saved: number; pct: number; target: number; planned_left: number;
  loan_projected: number; locked_after_closing: number; afc_reserved: number; installments: Installment[]; savings: Saving[]; upcoming: Upcoming[];
}
export interface NewDebt {
  name: string; type: Debt["type"]; balance: number; credit_limit: number | null; rate_ea: number | null; installment: number | null;
  charges: number; due_day: number | null;
}
export interface Bank { id: number | null; name: string; senders: string[]; account_id: number | null; card_id: number | null; active: boolean }
export interface Condition {
  id: number | null; name: string; metric: string; category_id: number | null; debt_id: number | null;
  op: string; value: number; action: "notify" | "suggest"; message: string | null; enabled: boolean;
}
export interface Alert { condition_id: number; subject: string; text: string; action: string }
export interface PreviewItem { name: string; side: Side; category: string | null; percent: boolean; value: number; include: boolean; note: string | null }
export interface Preview {
  items: PreviewItem[]; debts: { name: string; balance: number }[]; include_debts: boolean;
  goal: { total: number; closing_date: string | null; installments: unknown[]; savings: Saving[] } | null; include_goal: boolean;
  checks: { label: string; sheet: number; read: number }[]; missing: string[]; unknown_files: string[];
}
export type Theme = "light" | "dark" | "system";
export interface ClaudeState { desktop: boolean; connected: boolean; command: string }
export interface Settings { data_dir: string; backup_dir: string; autostart: boolean; theme: Theme }

export type DueStatus = "paid" | "late" | "today" | "upcoming";
export interface Due {
  bill_id: number | null; category_id: number | null; name: string; group: string; period: string; due_date: string; amount: number | null;
  status: DueStatus; paid_on: string | null; paid_amount: number | null; from_mail: boolean; hint: string | null;
}
export interface Agenda { month: Due[]; next: Due[] }
export interface Bill {
  id: number; name: string; plan_item_id: number | null; card: boolean; debt_id: number | null; account_id: number | null;
  due_day: number; every: number; first_month: string; mail_from: string | null; mail_subject: string | null;
  mail_text: string | null; mail_amount: boolean; mail_usd: boolean; hint: string | null; active: boolean;
}
export interface MonthTotal { month: string; income: number; spent: number; budget: number; categories: { name: string; spent: number }[] }
export interface CalendarDay { date: string; income: number; spent: number; balance: number | null; yields: number; cdt: number; adjustment: number }
export interface Calendar {
  account_id: number; account: string; confirmed: string | null; opening: number | null; days: CalendarDay[]; movements: Tx[];
}
export interface Wealth { month: string; saved: number; paid: number; debt: number }
export interface MailState { user: string | null; hour: number; last: string | null; error: string | null; unread: Unread[] }
export interface MailChecked { marked: string[]; added: number }
export interface Unread { id: string; sender: string; date: string; problem: string }
export interface PayslipItem { concept: string; amount: number }
export interface Payslip {
  period: string; net: number; planned: number; base: number; earnings: PayslipItem[]; deductions: PayslipItem[];
  outdated: { item_id: number; value: number } | null;
}

export const call = <T = void>(command: string, args?: Record<string, unknown>) => invoke<T>(command, args);

/** Consulta que se repite sola cuando cambian los datos. */
export function useData<T>(command: string, args?: Record<string, unknown>): T | undefined {
  const [data, setData] = useState<T>();
  const [error, setError] = useState<string>();
  const key = JSON.stringify(args ?? {});
  const latest = useRef(0);
  const load = useCallback(() => {
    const turn = ++latest.current;
    call<T>(command, JSON.parse(key)).then(
      (d) => turn === latest.current && setData(d),
      (e) => turn === latest.current && setError(String(e)),
    );
  }, [command, key]);
  useEffect(() => {
    load();
    const stop = listen("datos-cambiaron", load);
    return () => void stop.then((f) => f());
  }, [load]);
  if (error) throw new Error(error);
  return data;
}

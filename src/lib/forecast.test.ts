import { expect, test } from "vitest";
import type { Summary, Tx } from "./api";
import { forecast } from "./forecast";

const category = (fixed: boolean, budget: number, spent: number) => ({ category_id: 1, name: "", kind: "expense", fixed, budget, spent, pct: null, subs: [] });
const summary = (over: Partial<Summary>): Summary => ({
  month: "2027-01", income: 1_000_000, income_estimated: true, income_received: 0, spent: 0, committed: 300_000, available: 700_000, budget: 610_000,
  categories: [category(true, 300_000, 0), category(false, 310_000, 0)], uncategorized: 0, pending_count: 0,
  commitments: [{ category_id: 1, name: "Arriendo", amount: 200_000, due_date: "2027-01-05" }, { category_id: 2, name: "Otro", amount: 100_000, due_date: null }],
  ...over,
});
const expense = (date: string, amount: number) => ({ date, amount, kind: "expense", status: "confirmed", merchant: "Tienda" }) as Tx;

test("antes de empezar, el mes cierra con lo que nadie ha pedido", () => {
  const days = forecast(summary({}), [], "2026-12-29");
  expect(days[0].left).toBe(990_000);
  expect(days[4]).toMatchObject({ out: 200_000, names: ["Arriendo"], left: 750_000 });
  expect(days.at(-1)!.left).toBe(1_000_000 - 300_000 - 310_000);
});

test("a mitad de mes usa lo gastado y pasa a hoy lo vencido", () => {
  const s = summary({ spent: 50_000, categories: [category(false, 310_000, 50_000)] });
  const days = forecast(s, [expense("2026-12-31", 20_000), expense("2027-01-10", 30_000)], "2027-01-12");
  expect(days[0].left).toBe(980_000);
  expect(days[10].left).toBe(950_000);
  expect(days[11]).toMatchObject({ out: 200_000, left: 737_000 });
  expect(days.at(-1)!.left).toBe(1_000_000 - 50_000 - 300_000 - 260_000);
});

test("un mes cerrado solo cuenta lo gastado", () => {
  const days = forecast(summary({ commitments: [] }), [expense("2027-01-10", 30_000)], "2027-02-03");
  expect(days.at(-1)!.left).toBe(970_000);
});

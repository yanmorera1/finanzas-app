import { expect, test } from "vitest";
import { addMonths, budgetMonth, daysIn, money, moneyInput, parseMoney, parseRate, payday, rateInput, shortDay, shortMoney, typedMoney } from "./format";

test("lee lo que se escribe en pesos colombianos", () => {
  expect(parseMoney("71.250")).toBe(7_125_000);
  expect(parseMoney("$ 312.345,67")).toBe(31_234_567);
  expect(parseMoney("1500000")).toBe(150_000_000);
  expect(parseMoney("12,5")).toBe(1_250);
  expect(parseMoney("")).toBeNull();
  expect(parseMoney("1,2,3")).toBeNull();
});

test("da formato al escribir y al mostrar", () => {
  expect(typedMoney("1500000")).toBe("1.500.000");
  expect(typedMoney("0071250,456")).toBe("71.250,45");
  expect(typedMoney("abc")).toBe("");
  expect(moneyInput(31_234_567)).toBe("312.345,67");
  expect(money(-12_000)).toBe("-$120");
  expect(money(131_518_000)).toBe("$1.315.180");
});

test("la nómina de un mes abre el presupuesto del siguiente", () => {
  expect(["2026-12", "2027-01", "2027-02", "2027-05"].map(payday)).toEqual(["2026-12-30", "2027-01-28", "2027-02-25", "2027-05-28"]);
  expect(budgetMonth("2026-11-10", "2027-01")).toBe("2027-01");
  expect(budgetMonth("2027-01-27", "2027-01")).toBe("2027-01");
  expect(budgetMonth("2027-01-28", "2027-01")).toBe("2027-02");
  expect(budgetMonth("2027-02-01", "2027-01")).toBe("2027-02");
});

test("suma meses entre años", () => {
  expect(addMonths("2026-12", 1)).toBe("2027-01");
  expect(addMonths("2026-01", -1)).toBe("2025-12");
});

test("acorta montos y fechas para las gráficas", () => {
  expect([shortMoney(64_000_000), shortMoney(131_518_000), shortMoney(-99_980_000), shortMoney(5_000)]).toEqual(["$640\u00a0mil", "$1,3\u00a0M", "-$1\u00a0M", "$50"]);
  expect(shortDay("2027-01-05")).toBe("5 ene");
  expect([daysIn("2027-02"), daysIn("2027-12")]).toEqual([28, 31]);
});

test("la tasa se escribe con coma o punto", () => {
  expect([parseRate("8,25"), parseRate("7.50 %"), parseRate(" ")]).toEqual([0.0825, 0.075, null]);
  expect([rateInput(0.0825), rateInput(0.075), rateInput(null)]).toEqual(["8,25", "7,5", ""]);
  expect(() => parseRate("9,4,5")).toThrow();
});

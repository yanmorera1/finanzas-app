const pesos = new Intl.NumberFormat("es-CO", { maximumFractionDigits: 0 });

/** Centavos a `$1.234.567`. */
export function money(cents: number): string {
  const text = pesos.format(Math.abs(cents) / 100);
  return `${cents < 0 && text !== "0" ? "-" : ""}$${text}`;
}

/** Versión corta para ejes y etiquetas: `$640 mil`, `$1,3 M`. */
export function shortMoney(cents: number): string {
  const value = Math.abs(cents) / 100;
  const text = value >= 999_500
    ? `${(value / 1e6).toLocaleString("es-CO", { maximumFractionDigits: 1 })}\u00a0M`
    : value >= 1000 ? `${Math.round(value / 1000)}\u00a0mil` : String(Math.round(value));
  return `${cents < 0 ? "-" : ""}$${text}`;
}

/** Texto escrito a centavos. El punto separa miles y la coma, decimales. */
export function parseMoney(text: string): number | null {
  const clean = text.replace(/[^\d,]/g, "");
  if (!/^\d+(,\d{0,2})?$/.test(clean)) return null;
  const [whole, frac = ""] = clean.split(",");
  return Number(whole) * 100 + Number(frac.padEnd(2, "0"));
}

/** Da formato de miles mientras se escribe. */
export function typedMoney(text: string): string {
  const [whole, ...rest] = text.replace(/[^\d,]/g, "").split(",");
  const digits = whole.replace(/^0+(?=\d)/, "");
  const grouped = digits.replace(/\B(?=(\d{3})+$)/g, ".");
  return rest.length ? `${grouped},${rest.join("").slice(0, 2)}` : grouped;
}

export function moneyInput(cents: number): string {
  const frac = Math.abs(cents) % 100;
  return typedMoney(`${Math.floor(Math.abs(cents) / 100)}${frac ? `,${String(frac).padStart(2, "0")}` : ""}`);
}

/** Tasa escrita como porcentaje (`8,25`) a fracción. */
export function parseRate(text: string): number | null {
  const clean = text.replace(/[%\s]/g, "").replace(",", ".");
  if (!clean) return null;
  if (!/^\d+(\.\d*)?$/.test(clean)) throw new Error("Escribe la tasa como un porcentaje, por ejemplo 9,25");
  return Number((Number(clean) / 100).toFixed(8));
}
export const rateInput = (rate: number | null) => (rate ? String(Number((rate * 100).toFixed(6))).replace(".", ",") : "");

export function percent(value: number, digits = 0): string {
  return `${value.toLocaleString("es-CO", { maximumFractionDigits: digits })} %`;
}

const local = (iso: string) => new Date(`${iso.length === 7 ? `${iso}-01` : iso.slice(0, 10)}T12:00:00`);

export function day(iso: string): string {
  return local(iso).toLocaleDateString("es-CO", { day: "numeric", month: "long" });
}
export function weekday(iso: string): string {
  const name = local(iso).toLocaleDateString("es-CO", { weekday: "long" });
  return name[0].toUpperCase() + name.slice(1);
}
export function fullDate(iso: string): string {
  return local(iso).toLocaleDateString("es-CO", { day: "numeric", month: "long", year: "numeric" });
}
export function monthName(month: string): string {
  return local(month).toLocaleDateString("es-CO", { month: "long", year: "numeric" });
}

/** `20 ene` */
export function shortDay(iso: string): string {
  return `${Number(iso.slice(8, 10))} ${shortMonth(iso).split(" ")[0]}`;
}
export function daysBetween(from: string, to: string): number {
  return Math.round((local(to).getTime() - local(from).getTime()) / 86_400_000);
}
export function addDays(iso: string, n: number): string {
  return new Date(Date.parse(`${iso}T00:00:00Z`) + n * 86_400_000).toISOString().slice(0, 10);
}
export function daysIn(month: string): number {
  return daysBetween(`${month}-01`, `${addMonths(month, 1)}-01`);
}

/** `dic 2026` */
export function shortMonth(iso: string): string {
  return `${local(iso).toLocaleDateString("es-CO", { month: "short" }).replace(".", "")} ${iso.slice(0, 4)}`;
}

/** Hoy en Bogotá, como `YYYY-MM-DD`. */
export function today(): string {
  return new Date().toLocaleDateString("en-CA", { timeZone: "America/Bogota" });
}
export function currentMonth(): string {
  return today().slice(0, 7);
}
/** Cuando suele llegar la nómina: un día hábil antes del último día hábil del mes. No descuenta festivos. */
export function payday(month: string): string {
  const before = (iso: string) => {
    do iso = addDays(iso, -1); while (local(iso).getDay() % 6 === 0);
    return iso;
  };
  return before(before(`${addMonths(month, 1)}-01`));
}
/** El presupuesto que toca mirar: desde la nómina, el del mes que viene. */
export function budgetMonth(now: string, start: string): string {
  const month = now.slice(0, 7);
  const next = now >= payday(month) ? addMonths(month, 1) : month;
  return next > start ? next : start;
}
export function addMonths(month: string, n: number): string {
  const [y, m] = month.split("-").map(Number);
  const total = y * 12 + (m - 1) + n;
  return `${Math.floor(total / 12)}-${String((total % 12) + 1).padStart(2, "0")}`;
}

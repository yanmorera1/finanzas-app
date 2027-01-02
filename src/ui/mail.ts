import { useState } from "react";
import { call, type MailChecked } from "../lib/api";

/** Revisa el correo ya mismo y cuenta qué encontró. */
export function useMailCheck() {
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<{ bad: boolean; text: string }>();
  const check = async () => {
    setBusy(true);
    setMessage(undefined);
    try {
      const { marked, added } = await call<MailChecked>("mail_check");
      const text = [
        added > 0 && `Cargué ${added} ${added === 1 ? "movimiento" : "movimientos"}.`,
        marked.length > 0 && `Clasifiqué ${marked.join(", ")}.`,
      ].filter(Boolean).join(" ");
      setMessage({ bad: false, text: text || "No hay movimientos nuevos en el correo." });
    } catch (e) {
      setMessage({ bad: true, text: String(e) });
    } finally {
      setBusy(false);
    }
  };
  return { busy, message, check };
}

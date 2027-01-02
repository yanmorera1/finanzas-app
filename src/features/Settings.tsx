import { open } from "@tauri-apps/plugin-dialog";
import { useEffect, useState } from "react";
import { call, useData, type Account, type ClaudeState, type MailState, type Settings, type Theme } from "../lib/api";
import { day } from "../lib/format";
import { Card } from "../ui/charts";
import { Sea } from "../ui/Sea";
import { Dialog, Field, Form } from "../ui/ui";
import { ImportSheets } from "./ImportSheets";
import { Icon } from "../ui/Icon";

const TYPES: Record<string, string> = {
  savings: "Cuenta de ahorros", cash: "Efectivo", credit_card: "Tarjeta de crédito", loan: "Crédito", afc: "AFC", cdt: "CDT", other: "Otra",
};

const THEMES: [Theme, string][] = [["light", "Claro"], ["dark", "Oscuro"], ["system", "Como el sistema"]];

export function SettingsScreen() {
  const accounts = useData<Account[]>("accounts");
  const [settings, setSettings] = useState<Settings>();
  const [editing, setEditing] = useState<Partial<Account>>();
  const [error, setError] = useState<string>();
  const load = () => call<Settings>("settings").then(setSettings, (e) => setError(String(e)));
  useEffect(() => void load(), []);
  if (!accounts || !settings) return null;
  const attempt = (work: Promise<unknown>) => work.then(() => setError(undefined), (e) => setError(String(e))).then(load);
  const chooseDir = async () => {
    const dir = await open({ directory: true, title: "Carpeta de respaldos" });
    if (dir) await attempt(call("set_backup_dir", { dir }));
  };
  return (
    <>
      <Sea title="Ajustes" />
      {error && <p className="error" role="alert">{error}</p>}
      <div className="board settings">
        <div className="col">
          <Card title="Tema">
            <div className="segmented" role="radiogroup" aria-label="Tema">
              {THEMES.map(([theme, name]) => (
                <label key={theme}>
                  <input type="radio" name="theme" checked={settings.theme === theme} onChange={() => attempt(call("set_theme", { theme }))} /><span>{name}</span>
                </label>
              ))}
            </div>
          </Card>
          <Mail />
          <Card title="Equipo">
            <label className="check">
              <input type="checkbox" checked={settings.autostart} onChange={(e) => attempt(call("set_autostart", { enabled: e.target.checked }))} />
              Abrir al iniciar sesión, solo en la barra de menús
            </label>
            <div className="setting"><span>Respaldo diario<small>{settings.backup_dir}</small></span><button onClick={chooseDir}><Icon name="folder" />Cambiar carpeta</button></div>
            <div className="setting"><span>Datos<small>{settings.data_dir}</small></span></div>
          </Card>
        </div>
        <div className="col">
          <Card title="Cuentas" action={<button onClick={() => setEditing({ type: "savings" })}><Icon name="plus" />Agregar cuenta</button>}>
            {accounts.map((a) => (
              <button className="value-row" key={a.id} onClick={() => setEditing(a)}><span>{a.name}</span><small>{TYPES[a.type]}</small></button>
            ))}
          </Card>
          <ClaudeCard />
          <ImportSheets />
        </div>
      </div>
      {editing && <AccountDialog account={editing} onClose={() => setEditing(undefined)} />}
    </>
  );
}

function ClaudeCard() {
  const [state, setState] = useState<ClaudeState>();
  const [message, setMessage] = useState<string>();
  const [error, setError] = useState<string>();
  const load = () => call<ClaudeState>("claude_state").then(setState);
  const attempt = (work: () => Promise<string>) => work().then(
    (done) => { setMessage(done); setError(undefined); },
    (e) => { setMessage(undefined); setError(String(e)); },
  );
  useEffect(() => void attempt(async () => { await load(); return ""; }), []);
  if (!state) return error ? <p className="error">{error}</p> : null;
  const connect = () => attempt(async () => {
    await call("claude_connect");
    await load();
    return "Cierra Claude por completo y vuelve a abrirlo para que encuentre Finanzas.";
  });
  const copy = () => attempt(async () => {
    await navigator.clipboard.writeText(state.command);
    return "Comando copiado. Pégalo en la Terminal.";
  });
  return (
    <Card title="Claude" note="Pregúntale por tus cifras o pídele cambios al presupuesto, las reglas y los avisos. Te muestra cada cambio antes de aplicarlo y puedes deshacerlo en Presupuesto. No puede tocar movimientos, deudas ni ahorros. Lo que consulta sale de tu Mac, porque lo procesa Claude.">
      <div className="setting">
        <span>Claude para escritorio<small>{state.connected ? "Conectado" : state.desktop ? "Sin conectar" : "No está instalado en este equipo"}</small></span>
        {state.desktop && !state.connected && <button onClick={connect}><Icon name="link" />Conectar</button>}
      </div>
      <div className="setting"><span>Claude Code<small>{state.command}</small></span><button onClick={copy}><Icon name="copy" />Copiar comando</button></div>
      {message && <p role="status">{message}</p>}
      {error && <p className="error" role="alert">{error}</p>}
    </Card>
  );
}

function Mail() {
  const mail = useData<MailState>("mail_state");
  const [user, setUser] = useState("");
  const [password, setPassword] = useState("");
  if (!mail) return null;
  const connect = async () => {
    if (!user.includes("@") || !password) throw new Error("Escribe tu correo y la contraseña de aplicación");
    await call("mail_connect", { user, password });
    setPassword("");
  };
  const hour = (
    <Field label="Hora de la revisión y del recordatorio para clasificar" hint="Si la app está cerrada a esa hora, corre cuando la abras más tarde ese día.">
      <select value={mail.hour} onChange={(e) => void call("mail_hour", { hour: Number(e.target.value) })}>
        {Array.from({ length: 24 }, (_, h) => <option key={h} value={h}>{h}:00</option>)}
      </select>
    </Field>
  );
  return (
    <Card title="Correo" note="Busca en Gmail los comprobantes de los bancos que actives en Cuentas y los desprendibles de nómina. Lo que se repite en precio y fecha se clasifica solo; lo demás queda en «Por clasificar». Solo lee: no cambia ni borra correos.">
      {mail.user ? (
        <>
          <div className="setting">
            <span>{mail.user}<small>{mail.last ? `Última revisión: ${day(mail.last)} a las ${mail.last.slice(11, 16)}` : "Aún sin revisar"}</small></span>
            <button onClick={() => void call("mail_disconnect")}><Icon name="close" />Desconectar</button>
          </div>
          {mail.error && <p className="error">{mail.error}</p>}
          {hour}
        </>
      ) : (
        <Form submit={connect} action="Conectar">
          <Field label="Correo de Gmail"><input type="email" autoComplete="off" value={user} onChange={(e) => setUser(e.target.value)} /></Field>
          <Field label="Contraseña de aplicación" hint="Son 16 letras que crea Google en myaccount.google.com/apppasswords, con la verificación en dos pasos activa. Queda guardada en el Llavero de tu Mac.">
            <input type="password" autoComplete="off" value={password} onChange={(e) => setPassword(e.target.value)} />
          </Field>
          {hour}
        </Form>
      )}
    </Card>
  );
}

function AccountDialog({ account, onClose }: { account: Partial<Account>; onClose: () => void }) {
  const [name, setName] = useState(account.name ?? "");
  const [kind, setKind] = useState(account.type!);
  const save = async () => {
    await call("account_save", { id: account.id ?? null, name, kind });
    onClose();
  };
  return (
    <Dialog title={account.id ? "Editar cuenta" : "Agregar cuenta"} onClose={onClose}>
      <Form submit={save} action="Guardar" onCancel={onClose}>
        <Field label="Nombre"><input value={name} onChange={(e) => setName(e.target.value)} autoFocus /></Field>
        <Field label="Tipo">
          <select value={kind} onChange={(e) => setKind(e.target.value)}>
            {Object.entries(TYPES).map(([k, n]) => <option key={k} value={k}>{n}</option>)}
          </select>
        </Field>
      </Form>
    </Dialog>
  );
}

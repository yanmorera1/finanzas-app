# Finanzas

App de escritorio para llevar finanzas personales en pesos colombianos: presupuesto mensual, pagos, deudas, ahorros y proyectos personales, como un viaje o la compra de una vivienda. Los datos se guardan en una base SQLite en el propio equipo, sin servidor ni cuenta de usuario.

Es un proyecto personal en versión 0.1.0 (ver [Limitaciones](#limitaciones)). La base empieza vacía: el presupuesto, las deudas, los pagos y los proyectos se escriben en la app.

## Sistemas compatibles

| Sistema | Estado |
| --- | --- |
| macOS 12 o posterior | Compatible. Es el único sistema para el que se genera la app. |
| Windows | No disponible |
| Linux | No disponible |
| iPhone y Android | No disponible |

macOS 12 es el mínimo declarado en la configuración, pero no se ha probado en todas las versiones. El diseño sigue el Liquid Glass de macOS 27, así que en versiones anteriores puede verse distinto.

## Qué hace

- **Resumen:** lo disponible del mes, los próximos pagos, el ritmo de gasto y la evolución del patrimonio y las deudas.
- **Pagos:** qué hay que pagar y cuándo, con aviso desde las 9:00 si algo vence sin marcar.
- **Calendario:** movimientos de cada día y saldo de la cuenta al cierre.
- **Cuenta de ahorros:** cajitas y CDT con sus rendimientos, y comparación entre el saldo calculado y el real.
- **Presupuesto:** del salario a lo que queda libre, con historial de cambios, opción de deshacer y avisos configurables.
- **Movimientos:** ingresos y gastos, con los que faltan por clasificar y los comercios recordados.
- **Deudas:** saldo, tasa y cuota de cada una, con una simulación de cuánto antes terminarías y cuánto te ahorras en intereses si abonas cada mes, una sola vez o cada año, y de cuánto hay que abonar para salir en un plazo.
- **Proyectos:** opcionales. Cada uno puede llevar ahorros, los pagos de una cuota inicial, y el crédito si ya se está pagando. Muestra lo que falta y si los ahorros alcanzan para los próximos pagos.

La app sigue abierta en la barra de menús al cerrar la ventana. Desde ahí muestra lo disponible y un panel con el mes y los proyectos. Para cerrarla del todo, usa «Salir» en el menú del ícono (clic derecho).

## Instalación

No hay un instalador para descargar: la app se compila en el Mac donde se va a usar.

### Requisitos

- Herramientas de línea de comandos de Xcode: `xcode-select --install`
- [Rust](https://rustup.rs), versión estable reciente
- [Node.js](https://nodejs.org) 22.13 o posterior de la rama 22, o 24

### Pasos

```bash
git clone https://github.com/yanmorera1/finanzas-app.git
cd finanzas-app
npm install
npx tauri build
```

La primera compilación tarda varios minutos. Al terminar:

1. Arrastra `target/release/bundle/macos/Finanzas.app` a Aplicaciones.
2. Ábrela y acepta las notificaciones si quieres recibir los avisos.

La app no está firmada con una cuenta de desarrollador de Apple. Si copias el `.app` a otro Mac, macOS puede bloquearlo; allí es mejor compilarlo de nuevo.

### Actualizar

```bash
git pull
npm install
npx tauri build
```

Cierra Finanzas con «Salir», reemplaza la app en Aplicaciones y ábrela. Los datos se conservan. Si usas la conexión con Claude, cierra Claude por completo y vuelve a abrirlo.

## Configuración

Todo es opcional y está en **Ajustes**, salvo los bancos, que están en **Cuentas**.

- **Importar hojas:** carga el presupuesto, las deudas y el plan de compra de un apartamento desde los CSV Presupuestos, Tablas, Creditos, Tabla con propuestas, Ahorros y Ahorros Cuenta AFC. Hacen falta los seis, con la forma de los de `fixtures/hojas`. Antes de guardar muestra los totales para compararlos.
- **Correo:** revisa Gmail una vez al día, a las 20:00 salvo que elijas otra hora, y busca comprobantes de pago y desprendibles de nómina. Necesita una [contraseña de aplicación](https://myaccount.google.com/apppasswords) de Google, que exige la verificación en dos pasos. No cambia ni borra correos.
- **Bancos:** de cuáles leer avisos y a qué cuenta o tarjeta va cada uno. Trae Nu, PSE, Rappi, Lulo y Davivienda activos, y Bancolombia, Nequi, Daviplata, BBVA y Banco de Bogotá para activar. Se puede agregar otro con la dirección desde la que avisa.
- **Claude:** permite consultar las cifras y proponer cambios al presupuesto, las reglas y los avisos desde Claude para escritorio o Claude Code. No puede tocar movimientos, deudas ni ahorros.
- **Equipo:** apertura al iniciar sesión y carpeta de respaldos.

## Datos y privacidad

- Base de datos: `~/Library/Application Support/app.finanzas.personal/finanzas.sqlite`
- Respaldos: uno por día, los 14 más recientes, en la subcarpeta `respaldos` o en la que elijas.
- La contraseña del correo se guarda en el Llavero de macOS.
- La app se conecta a Gmail, si lo activas, y a datos.gov.co para consultar la TRM cuando llega un cobro en dólares. A datos.gov.co solo le envía la fecha.
- Si conectas Claude, lo que le consultes sale del equipo, porque lo procesa Claude.

## Desarrollo

La interfaz usa React y TypeScript; el resto es Rust con Tauri 2.

```bash
npx tauri dev            # abre la app en modo de desarrollo
npm test                 # pruebas de la interfaz
cargo test --workspace   # pruebas de Rust
```

Cierra antes la app instalada, porque solo puede haber una abierta. Por defecto, el modo de desarrollo usa la misma base de datos que la app instalada. Para trabajar con otra, indica una carpeta:

```bash
FINANZAS_DATOS=/tmp/finanzas-dev npx tauri dev
```

| Carpeta | Contenido |
| --- | --- |
| `src/` | Interfaz |
| `src-tauri/` | App de Tauri: ventanas, barra de menús, correo y avisos |
| `crates/core/` | Base de datos y cálculos |
| `crates/mcp/` | Servidor MCP para Claude |
| `fixtures/` | Datos de prueba |

## Limitaciones

- El correo solo funciona con Gmail. No hay conexión directa con los bancos: solo se leen los avisos que envían.
- Los avisos de Nu, PSE, Rappi, Lulo y Davivienda tienen un lector propio. Los demás bancos se leen por la frase del aviso («Compraste $45.900 en…»), sin haberlo probado con correos reales. Lo que no se pueda leer queda en Pagos para agregarlo a mano.
- Los desprendibles de nómina solo se leen si los envía Siigo.
- La simulación usa una tasa fija y pesos. No calcula créditos en UVR ni con tasa variable.
- Solo se actualizan bases de datos desde la versión 9.

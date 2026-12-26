<p align="center">
  <img src="assets/icon.png" alt="RocaDub Icono" width="96" />
</p>

<h1 align="center">RocaDub</h1>

<p align="center">
  <strong>Doblador de subtítulos en tiempo real para Windows</strong><br />
  Escrito en <strong>Rust</strong> · OCR nativo offline · Voz SAPI5 a 0 ms · ~7.8 MB portable · 0% CPU/GPU en segundo plano
</p>

<p align="center">
  <a href="https://github.com/RocamanMC/RocaDub/releases/latest/download/roca-dub.exe">
    <img src="https://img.shields.io/badge/Descargar_roca--dub.exe-v4.0.0-10D694?style=for-the-badge&logo=windows&logoColor=white" alt="Descargar roca-dub.exe" />
  </a>
  <a href="https://github.com/RocamanMC/RocaDub/releases/latest">
    <img src="https://img.shields.io/badge/GitHub-Releases-22D3EE?style=for-the-badge&logo=github&logoColor=white" alt="Ver Releases" />
  </a>
  <img src="https://img.shields.io/badge/Hecho_en-Rust-0E4A5C?style=for-the-badge&logo=rust&logoColor=white" alt="Rust" />
</p>

---

## 📸 Interfaz

<p align="center">
  <img src="assets/screenshot.png" alt="Interfaz de RocaDub v4.0" width="660" />
</p>

---

## ⬇️ Descarga directa

1. Descarga **[`roca-dub.exe`](https://github.com/RocamanMC/RocaDub/releases/latest/download/roca-dub.exe)** desde la sección de [Releases](https://github.com/RocamanMC/RocaDub/releases/latest).
2. Ejecútalo directamente: **no necesita instalador, Python ni librerías externas**.
3. Pulsa **Calibrar** (`Ctrl + Alt + C`), selecciona la zona de subtítulos en pantalla y pulsa **Activar** (`Ctrl + Alt + G`).

---

## ✨ Características Principales

- **OCR nativo de Windows (`Windows.Media.Ocr`)** + **detección rápida de cambios por luminancia**: si el subtítulo no cambia, no gasta CPU ejecutando OCR.
- **Voz nativa SAPI5 a 0 ms**:
  - Detecta dinámicamente todas las voces instaladas en Windows.
  - Voz independiente para **Traducción** y para **Original**.
  - Volumen (`0%–100%`), velocidad (`-6` a `+8`), botón **Pausa voz / Reanudar** y **Parar** instantáneo.
  - 2 modos de cola: **Salto al presente** (prioriza el diálogo actual sin lag) o **Secuencial** (cola acotada de máx. 2).
- **Traducción rápida con respaldo automático**: conexión *keep-alive* (`Google Chrome Dict` → `Google Web` → `DuckDuckGo` → `MyMemory`) + caché en memoria a 0 ms.
- **Detección de personajes (`Nombre: diálogo`)**: asigna una voz y ajuste de velocidad distinto por personaje, con opción para omitir el nombre al hablar.
- **Perfiles personalizables**: crea perfiles distintos (*Personalizado*, *General*, juegos, series, vídeos…) con su propia zona de subtítulos, idiomas, intervalo de escaneo y *cooldown* antirrepetición.
- **Vista previa en vivo** de la zona calibrada.
- **Historial en vivo** con marca de tiempo, idioma detectado, personaje, proveedor, latencia (`OCR ms · Tr ms`), **Repetir voz** y **Copiar**.
- **Overlay HUD flotante personalizable**: arrastrable (al desactivar *Bloquear clics*), modo *click-through*, tamaño de letra y opacidad ajustables.
- **Glosario personalizado** (reemplazos antes de hablar) y **Filtro de palabras ignoradas** (`FPS`, `PING`, `LOADING`…).
- **Atajos globales grabados desde el teclado** con registro en caliente.
- **Modo segundo plano ligero**: al pulsar `X` se oculta en la bandeja del sistema, libera RAM e impide instancias duplicadas.

---

## ⌨️ Atajos por defecto

| Atajo | Acción |
| :--- | :--- |
| **`Ctrl + Alt + G`** | Activar / Pausar el centinela |
| **`Ctrl + Alt + X`** | Parar / silenciar la voz al instante |
| **`Ctrl + Alt + C`** | Calibrar la zona de subtítulos |
| **`Ctrl + Alt + V`** | Probar la voz activa |

*(Todos los atajos se pueden cambiar desde la pestaña **Atajos** pulsando las teclas directamente.)*

---

## 🛠️ Compilar desde el código fuente

Requisitos: Rust (`cargo`) en Windows.

```powershell
cargo build --release
```

El ejecutable portable se genera en `target/release/roca-dub.exe`.

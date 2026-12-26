use std::collections::VecDeque;
use std::ffi::c_void;
use std::sync::{mpsc, Mutex, OnceLock};
use std::thread;
use std::time::Duration;
use windows::core::{w, HSTRING};
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, POINT};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, GetDIBits,
    GetMonitorInfoW, MonitorFromPoint, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, MONITORINFO, MONITOR_DEFAULTTONEAREST, SRCCOPY,
};
use windows::Win32::Media::Speech::{
    ISpObjectToken, ISpObjectTokenCategory, ISpVoice, SpObjectTokenCategory, SpVoice, SPF_ASYNC,
    SPF_PURGEBEFORESPEAK,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Diagnostics::Debug::Beep;
use windows::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, SetProcessWorkingSetSize,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetCursorPos, SetForegroundWindow, ShowWindow, SW_RESTORE,
};

#[derive(Clone, Debug)]
pub struct VoiceInfo {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Copy, Debug)]
pub struct MonitorRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Captura los límites del monitor donde está actualmente el ratón.
pub fn current_monitor_bounds() -> MonitorRect {
    unsafe {
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut info).as_bool() {
            let r = info.rcMonitor;
            return MonitorRect {
                x: r.left,
                y: r.top,
                width: (r.right - r.left).max(1),
                height: (r.bottom - r.top).max(1),
            };
        }
        MonitorRect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        }
    }
}

/// Captura un rectángulo en coordenadas virtuales de pantalla (soporta multi-monitor).
/// Devuelve `(buffer_bgra, width, height)`.
pub fn capture_rect_bgra(x1: i32, y1: i32, x2: i32, y2: i32) -> Result<(Vec<u8>, i32, i32), String> {
    let left = x1.min(x2);
    let top = y1.min(y2);
    let width = (x2 - x1).abs().max(1);
    let height = (y2 - y1).abs().max(1);

    unsafe {
        let hdc_screen = GetDC(None);
        if hdc_screen.0.is_null() {
            return Err("No se pudo obtener DC de pantalla".to_string());
        }
        let hdc_mem = CreateCompatibleDC(Some(hdc_screen));
        let hbmp = CreateCompatibleBitmap(hdc_screen, width, height);
        let old = SelectObject(hdc_mem, hbmp.into());

        let _ = BitBlt(
            hdc_mem,
            0,
            0,
            width,
            height,
            Some(hdc_screen),
            left,
            top,
            SRCCOPY,
        );

        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = width;
        bmi.bmiHeader.biHeight = -height; // Top-down
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB.0;

        let mut pixels = vec![0u8; (width as usize) * (height as usize) * 4];
        GetDIBits(
            hdc_mem,
            hbmp,
            0,
            height as u32,
            Some(pixels.as_mut_ptr() as *mut c_void),
            &mut bmi,
            DIB_RGB_COLORS,
        );

        SelectObject(hdc_mem, old);
        let _ = DeleteObject(hbmp.into());
        let _ = DeleteDC(hdc_mem);
        ReleaseDC(None, hdc_screen);

        Ok((pixels, width, height))
    }
}

pub fn capture_current_monitor_bgra() -> Result<(MonitorRect, Vec<u8>), String> {
    let mon = current_monitor_bounds();
    let (buf, _, _) = capture_rect_bgra(mon.x, mon.y, mon.x + mon.width, mon.y + mon.height)?;
    Ok((mon, buf))
}

/// Convierte un buffer BGRA a un pequeño vector de luminancia (128x32) para detectar cambios en ~0.1ms.
pub fn downsample_luma(bgra: &[u8], width: i32, height: i32, dst_w: usize, dst_h: usize) -> Vec<u8> {
    let w = width.max(1) as usize;
    let h = height.max(1) as usize;
    let mut out = Vec::with_capacity(dst_w * dst_h);
    for dy in 0..dst_h {
        let sy = (dy * h) / dst_h;
        for dx in 0..dst_w {
            let sx = (dx * w) / dst_w;
            let idx = (sy * w + sx) * 4;
            if idx + 2 < bgra.len() {
                let b = bgra[idx] as u32;
                let g = bgra[idx + 1] as u32;
                let r = bgra[idx + 2] as u32;
                let luma = (r * 3 + g * 6 + b) / 10;
                out.push(luma as u8);
            } else {
                out.push(0);
            }
        }
    }
    out
}

pub fn mean_abs_diff(a: &[u8], b: &[u8]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 255.0;
    }
    let sum: u64 = a
        .iter()
        .zip(b.iter())
        .map(|(x, y)| (*x as i32 - *y as i32).unsigned_abs() as u64)
        .sum();
    sum as f32 / a.len() as f32
}

/// Convierte BGRA a RGBA para mostrar como miniatura en `egui`.
pub fn bgra_to_rgba_thumb(bgra: &[u8], width: i32, height: i32, max_w: usize, max_h: usize) -> (Vec<u8>, usize, usize) {
    let w = width.max(1) as usize;
    let h = height.max(1) as usize;
    let scale = (max_w as f32 / w as f32).min(max_h as f32 / h as f32).min(1.0);
    let tw = ((w as f32 * scale).round() as usize).max(1);
    let th = ((h as f32 * scale).round() as usize).max(1);

    let mut rgba = vec![0u8; tw * th * 4];
    for dy in 0..th {
        let sy = (dy * h) / th;
        for dx in 0..tw {
            let sx = (dx * w) / tw;
            let src = (sy * w + sx) * 4;
            let dst = (dy * tw + dx) * 4;
            if src + 3 < bgra.len() {
                rgba[dst] = bgra[src + 2];
                rgba[dst + 1] = bgra[src + 1];
                rgba[dst + 2] = bgra[src];
                rgba[dst + 3] = 255;
            }
        }
    }
    (rgba, tw, th)
}

/// OCR nativo de Windows (`Windows.Media.Ocr`) offline y ultrarrápido.
/// Devuelve las líneas ordenadas de arriba a abajo.
pub fn ocr_lines_from_bgra(bgra: &[u8], width: i32, height: i32) -> Result<Vec<String>, String> {
    if width <= 0 || height <= 0 || bgra.is_empty() {
        return Ok(Vec::new());
    }

    let engine = OcrEngine::TryCreateFromUserProfileLanguages()
        .map_err(|e| format!("OCR no disponible: {e}"))?;

    let stream = InMemoryRandomAccessStream::new().map_err(|e| e.to_string())?;
    let writer = DataWriter::CreateDataWriter(&stream).map_err(|e| e.to_string())?;
    writer.WriteBytes(bgra).map_err(|e| e.to_string())?;
    writer.StoreAsync().map_err(|e| e.to_string())?.get().map_err(|e| e.to_string())?;
    let buffer = writer.DetachBuffer().map_err(|e| e.to_string())?;

    let bitmap = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
        &buffer,
        BitmapPixelFormat::Bgra8,
        width,
        height,
        BitmapAlphaMode::Premultiplied,
    )
    .map_err(|e| format!("Error creando bitmap OCR: {e}"))?;

    let result = engine
        .RecognizeAsync(&bitmap)
        .map_err(|e| e.to_string())?
        .get()
        .map_err(|e| format!("Error ejecutando OCR: {e}"))?;

    let lines = result.Lines().map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for line in lines {
        if let Ok(txt) = line.Text() {
            let s = txt.to_string_lossy().trim().to_string();
            if !s.is_empty() {
                out.push(s);
            }
        }
    }
    Ok(out)
}

/// Lista todas las voces SAPI5 instaladas en Windows.
pub fn list_installed_voices() -> Vec<VoiceInfo> {
    let mut voices = Vec::new();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let cat: Result<ISpObjectTokenCategory, _> =
            CoCreateInstance(&SpObjectTokenCategory, None, CLSCTX_ALL);
        if let Ok(cat) = cat {
            let reg_path = w!(r"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Speech\Voices");
            if cat.SetId(reg_path, false).is_ok() {
                if let Ok(tokens) = cat.EnumTokens(None, None) {
                    let mut count = 0u32;
                    let _ = tokens.GetCount(&mut count);
                    for i in 0..count {
                        if let Ok(token) = tokens.Item(i) {
                            let id = token
                                .GetId()
                                .map(|p| p.to_string().unwrap_or_default())
                                .unwrap_or_default();
                            let name = token
                                .GetStringValue(None)
                                .map(|p| p.to_string().unwrap_or_default())
                                .unwrap_or_else(|_| format!("Voz {}", i + 1));
                            if !id.is_empty() {
                                voices.push(VoiceInfo { id, name });
                            }
                        }
                    }
                }
            }
        }
        CoUninitialize();
    }
    voices
}

enum TtsCommand {
    Speak {
        text: String,
        voice_id: String,
        volume: u8,
        rate: i32,
        interrupt: bool,
    },
    Stop,
    TogglePause,
}

static TTS_TX: OnceLock<mpsc::Sender<TtsCommand>> = OnceLock::new();

fn tts_sender() -> &'static mpsc::Sender<TtsCommand> {
    TTS_TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<TtsCommand>();
        let queue_store = Mutex::new(VecDeque::<TtsCommand>::new());
        thread::spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let voice: Result<ISpVoice, _> = CoCreateInstance(&SpVoice, None, CLSCTX_ALL);
            let Ok(voice) = voice else {
                CoUninitialize();
                return;
            };

            // Cache de tokens por ID para cambio instantáneo de voz
            let mut token_cache: std::collections::HashMap<String, ISpObjectToken> =
                std::collections::HashMap::new();
            let cat: Result<ISpObjectTokenCategory, _> =
                CoCreateInstance(&SpObjectTokenCategory, None, CLSCTX_ALL);
            if let Ok(cat) = cat {
                let reg_path = w!(r"HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Speech\Voices");
                if cat.SetId(reg_path, false).is_ok() {
                    if let Ok(tokens) = cat.EnumTokens(None, None) {
                        let mut count = 0u32;
                        let _ = tokens.GetCount(&mut count);
                        for i in 0..count {
                            if let Ok(tok) = tokens.Item(i) {
                                if let Ok(id_pw) = tok.GetId() {
                                    if let Ok(id_str) = id_pw.to_string() {
                                        token_cache.insert(id_str, tok);
                                    }
                                }
                            }
                        }
                    }
                }
            }

            let mut current_voice_id = String::new();
            let mut paused = false;

            loop {
                match rx.recv_timeout(Duration::from_millis(60)) {
                    Ok(TtsCommand::Stop) => {
                        paused = false;
                        if let Ok(mut q) = queue_store.lock() {
                            q.clear();
                        }
                        let _ = voice.Resume();
                        let empty = HSTRING::from("");
                        let _ = voice.Speak(
                            &empty,
                            (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0) as u32,
                            None,
                        );
                    }
                    Ok(TtsCommand::TogglePause) => {
                        if paused {
                            let _ = voice.Resume();
                            paused = false;
                        } else {
                            let _ = voice.Pause();
                            paused = true;
                        }
                    }
                    Ok(cmd @ TtsCommand::Speak { interrupt, .. }) => {
                        if paused {
                            let _ = voice.Resume();
                            paused = false;
                        }
                        if interrupt {
                            if let Ok(mut q) = queue_store.lock() {
                                q.clear();
                                q.push_back(cmd);
                            }
                        } else if let Ok(mut q) = queue_store.lock() {
                            // Máximo 2 en espera para no acumular retraso en juegos rápidos
                            while q.len() >= 2 {
                                q.pop_front();
                            }
                            q.push_back(cmd);
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }

                // Procesar siguiente locución
                let next = if let Ok(mut q) = queue_store.lock() {
                    if let Some(TtsCommand::Speak { interrupt: true, .. }) = q.front() {
                        q.pop_front()
                    } else if let Some(status) = voice_status_is_done(&voice) {
                        if status {
                            q.pop_front()
                        } else {
                            None
                        }
                    } else {
                        q.pop_front()
                    }
                } else {
                    None
                };

                if let Some(TtsCommand::Speak {
                    text,
                    voice_id,
                    volume,
                    rate,
                    interrupt,
                }) = next
                {
                    if !voice_id.is_empty() && voice_id != current_voice_id {
                        if let Some(tok) = token_cache.get(&voice_id) {
                            let _ = voice.SetVoice(tok);
                            current_voice_id = voice_id;
                        }
                    }
                    let _ = voice.SetVolume(volume.min(100) as u16);
                    let _ = voice.SetRate(rate.clamp(-10, 10));
                    let flags = if interrupt {
                        (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0) as u32
                    } else {
                        SPF_ASYNC.0 as u32
                    };
                    let htxt = HSTRING::from(text.as_str());
                    let _ = voice.Speak(&htxt, flags, None);
                }
            }
            CoUninitialize();
        });
        tx
    })
}

unsafe fn voice_status_is_done(voice: &ISpVoice) -> Option<bool> {
    let mut status = windows::Win32::Media::Speech::SPVOICESTATUS::default();
    if voice.GetStatus(&mut status, std::ptr::null_mut()).is_ok() {
        // dwRunningState: 1 = SPRS_DONE, 2 = SPRS_IS_SPEAKING
        return Some(status.dwRunningState != 2);
    }
    None
}

pub fn speak(text: String, voice_id: String, volume: u8, rate: i32, interrupt: bool) {
    if text.trim().is_empty() {
        return;
    }
    let _ = tts_sender().send(TtsCommand::Speak {
        text,
        voice_id,
        volume,
        rate,
        interrupt,
    });
}

pub fn stop_speech() {
    let _ = tts_sender().send(TtsCommand::Stop);
}

pub fn toggle_pause_speech() {
    let _ = tts_sender().send(TtsCommand::TogglePause);
}

pub fn play_beep(active: bool) {
    thread::spawn(move || unsafe {
        if active {
            let _ = Beep(987, 70);
            let _ = Beep(1318, 90);
        } else {
            let _ = Beep(880, 70);
            let _ = Beep(587, 90);
        }
    });
}

/// Libera páginas de memoria física no usadas cuando se oculta a la bandeja.
pub fn trim_working_set() {
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

/// Garantiza una sola instancia de RocaDub activa.
pub fn ensure_single_instance() -> bool {
    unsafe {
        let handle = CreateMutexW(None, false, w!("Local\\RocaDub_SingleInstance_Mutex"));
        if let Ok(h) = handle {
            if GetLastError() == ERROR_ALREADY_EXISTS {
                if let Ok(hwnd) = FindWindowW(None, w!("RocaDub")) {
                    if !hwnd.0.is_null() {
                        let _ = ShowWindow(hwnd, SW_RESTORE);
                        let _ = SetForegroundWindow(hwnd);
                    }
                }
                let _ = h;
                return false;
            }
            let _ = h;
        }
        true
    }
}

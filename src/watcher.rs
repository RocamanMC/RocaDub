use crate::config::{AppConfig, DubMode, QueueMode};
use crate::translator::{
    apply_glossary, clean_ocr_line, normalize_for_tts, text_similarity, translate_fast,
};
use crate::win_native;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct DialogueEntry {
    pub timestamp: String,
    pub speaker: Option<String>,
    pub original: String,
    pub translated: String,
    pub detected_lang: String,
    pub provider: String,
    pub ocr_ms: u64,
    pub trans_ms: u64,
    pub from_cache: bool,
}

#[derive(Clone, Debug)]
pub enum WatcherEvent {
    Dialogue(DialogueEntry),
    Preview {
        rgba: Vec<u8>,
        width: usize,
        height: usize,
    },
    Stats {
        scan_ms: u64,
        ocr_ms: u64,
        frames_skipped: u64,
        ocr_runs: u64,
    },
    Error(String),
}

pub struct WatcherHandle {
    running: Arc<AtomicBool>,
    shared_cfg: Arc<Mutex<AppConfig>>,
    recent_lines: Arc<Mutex<HashMap<String, Instant>>>,
    tx: Sender<WatcherEvent>,
}

impl WatcherHandle {
    pub fn new(initial_cfg: AppConfig, tx: Sender<WatcherEvent>) -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
            shared_cfg: Arc::new(Mutex::new(initial_cfg)),
            recent_lines: Arc::new(Mutex::new(HashMap::new())),
            tx,
        }
    }

    pub fn update_config(&self, cfg: &AppConfig) {
        if let Ok(mut guard) = self.shared_cfg.lock() {
            *guard = cfg.clone();
        }
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::Relaxed)
    }

    pub fn clear_memory(&self) {
        if let Ok(mut m) = self.recent_lines.lock() {
            m.clear();
        }
        win_native::stop_speech();
    }

    pub fn capture_preview_once(&self, ctx: egui::Context) {
        let region = self
            .shared_cfg
            .lock()
            .ok()
            .map(|c| c.active_profile().subtitle_region)
            .unwrap_or([280, 820, 1640, 1020]);
        let tx = self.tx.clone();
        thread::spawn(move || {
            if let Ok((bgra, w, h)) =
                win_native::capture_rect_bgra(region[0], region[1], region[2], region[3])
            {
                let (rgba, tw, th) = win_native::bgra_to_rgba_thumb(&bgra, w, h, 460, 120);
                let _ = tx.send(WatcherEvent::Preview {
                    rgba,
                    width: tw,
                    height: th,
                });
                ctx.request_repaint();
            }
        });
    }

    pub fn start(&self, ctx: egui::Context) {
        if self.running.swap(true, Ordering::SeqCst) {
            return;
        }
        if let Ok(mut m) = self.recent_lines.lock() {
            m.clear();
        }

        let beep = self
            .shared_cfg
            .lock()
            .map(|c| c.beep_feedback)
            .unwrap_or(true);
        if beep {
            win_native::play_beep(true);
        }

        let running = Arc::clone(&self.running);
        let shared_cfg = Arc::clone(&self.shared_cfg);
        let recent_lines = Arc::clone(&self.recent_lines);
        let tx = self.tx.clone();

        // Canal acotado (2 elementos) para priorizar el presente sin acumular cola
        let (line_tx, line_rx) = mpsc::sync_channel::<(String, u64)>(2);

        // Hilo trabajador de traducción + TTS
        let running_w = Arc::clone(&running);
        let cfg_w = Arc::clone(&shared_cfg);
        let tx_w = tx.clone();
        let ctx_w = ctx.clone();
        thread::spawn(move || {
            while running_w.load(Ordering::Relaxed) {
                let Ok((line_text, ocr_ms)) = line_rx.recv_timeout(Duration::from_millis(120))
                else {
                    continue;
                };
                if !running_w.load(Ordering::Relaxed) {
                    break;
                }

                let cfg = match cfg_w.lock() {
                    Ok(g) => g.clone(),
                    Err(_) => continue,
                };
                let prof = cfg.active_profile();
                let (speaker, body_text) = parse_speaker(&line_text);
                let text_to_translate = if cfg.strip_speaker_prefix {
                    body_text.as_str()
                } else {
                    line_text.as_str()
                };

                let t_start = Instant::now();
                let (mut spoken, detected, provider, from_cache) = match prof.mode {
                    DubMode::Translate => {
                        translate_fast(text_to_translate, &prof.source_lang, &prof.target_lang)
                    }
                    DubMode::Original => (
                        text_to_translate.to_string(),
                        prof.source_lang.clone(),
                        "Original".to_string(),
                        true,
                    ),
                };
                let trans_ms = t_start.elapsed().as_millis() as u64;

                if !running_w.load(Ordering::Relaxed) || spoken.trim().is_empty() {
                    continue;
                }

                // Aplicar glosario del usuario antes de pronunciar
                spoken = apply_glossary(&spoken, &cfg.glossary);
                let tts_text = normalize_for_tts(&spoken, &prof.target_lang);

                let mut voice_id = match prof.mode {
                    DubMode::Translate => cfg.voice_translate.clone(),
                    DubMode::Original => cfg.voice_original.clone(),
                };
                let mut final_rate = cfg.speaking_rate;
                if let Some(ref spk) = speaker {
                    let spk_lower = spk.to_lowercase();
                    if let Some(rule) = cfg
                        .character_voices
                        .iter()
                        .find(|r| !r.name.trim().is_empty() && r.name.trim().to_lowercase() == spk_lower)
                    {
                        if !rule.voice_id.is_empty() {
                            voice_id = rule.voice_id.clone();
                        }
                        final_rate = (final_rate + rule.rate_offset).clamp(-10, 10);
                    }
                }
                let interrupt = cfg.queue_mode == QueueMode::Interrupt;

                win_native::speak(tts_text, voice_id, cfg.volume, final_rate, interrupt);

                let entry = DialogueEntry {
                    timestamp: current_hhmmss(),
                    speaker,
                    original: body_text,
                    translated: spoken,
                    detected_lang: detected,
                    provider,
                    ocr_ms,
                    trans_ms,
                    from_cache,
                };
                let _ = tx_w.send(WatcherEvent::Dialogue(entry));
                ctx_w.request_repaint();
            }
        });

        // Hilo escáner de pantalla + diff + OCR nativo
        let ctx_s = ctx;
        thread::spawn(move || {
            let mut last_luma: Option<Vec<u8>> = None;
            let mut frames_skipped: u64 = 0;
            let mut ocr_runs: u64 = 0;
            let mut last_preview = Instant::now() - Duration::from_secs(10);
            let mut last_stats = Instant::now();

            while running.load(Ordering::Relaxed) {
                let tick_start = Instant::now();
                let (region, interval_ms, cooldown_secs, min_chars, diff_thr, sim_thr, ignore_kw) =
                    match shared_cfg.lock() {
                        Ok(c) => {
                            let p = c.active_profile();
                            (
                                p.subtitle_region,
                                p.scan_interval_ms.clamp(60, 1000),
                                p.cooldown_secs.max(1.0),
                                c.min_chars.max(2),
                                c.diff_threshold.max(0.5),
                                c.similarity_threshold.clamp(0.5, 0.98),
                                c.ignore_keywords.clone(),
                            )
                        }
                        Err(_) => {
                            thread::sleep(Duration::from_millis(120));
                            continue;
                        }
                    };

                match win_native::capture_rect_bgra(region[0], region[1], region[2], region[3]) {
                    Ok((bgra, w, h)) => {
                        // Actualizar vista previa como máximo cada 1.2s para no gastar CPU/GPU
                        if last_preview.elapsed() >= Duration::from_millis(1200) {
                            let (rgba, tw, th) =
                                win_native::bgra_to_rgba_thumb(&bgra, w, h, 460, 120);
                            let _ = tx.send(WatcherEvent::Preview {
                                rgba,
                                width: tw,
                                height: th,
                            });
                            last_preview = Instant::now();
                        }

                        let luma = win_native::downsample_luma(&bgra, w, h, 128, 32);
                        let changed = match &last_luma {
                            Some(prev) => win_native::mean_abs_diff(&luma, prev) >= diff_thr,
                            None => true,
                        };
                        last_luma = Some(luma);

                        if !changed {
                            frames_skipped += 1;
                        } else {
                            let ocr_t0 = Instant::now();
                            match win_native::ocr_lines_from_bgra(&bgra, w, h) {
                                Ok(lines) => {
                                    let ocr_ms = ocr_t0.elapsed().as_millis() as u64;
                                    ocr_runs += 1;

                                    for raw in lines {
                                        let cleaned = clean_ocr_line(&raw);
                                        if cleaned.chars().count() < min_chars {
                                            continue;
                                        }
                                        let lower = cleaned.to_lowercase();
                                        if ignore_kw.iter().any(|k| {
                                            let kw = k.trim().to_lowercase();
                                            !kw.is_empty() && lower.contains(&kw)
                                        }) {
                                            continue;
                                        }

                                        let is_dup = if let Ok(mut recent) = recent_lines.lock() {
                                            let now = Instant::now();
                                            recent.retain(|_, t| {
                                                now.duration_since(*t).as_secs_f32() < cooldown_secs
                                            });
                                            let mut found = false;
                                            let mut refresh_key: Option<String> = None;
                                            for (past, _) in recent.iter() {
                                                if text_similarity(past, &lower) >= sim_thr
                                                    || ((lower.contains(past.as_str())
                                                        || past.contains(lower.as_str()))
                                                        && lower.len().abs_diff(past.len()) < 8)
                                                {
                                                    found = true;
                                                    refresh_key = Some(past.clone());
                                                    break;
                                                }
                                            }
                                            if let Some(rk) = refresh_key {
                                                recent.insert(rk, now);
                                            } else {
                                                recent.insert(lower, now);
                                            }
                                            found
                                        } else {
                                            false
                                        };

                                        if !is_dup {
                                            let _ = line_tx.try_send((cleaned, ocr_ms));
                                        }
                                    }

                                    let scan_ms = tick_start.elapsed().as_millis() as u64;
                                    let _ = tx.send(WatcherEvent::Stats {
                                        scan_ms,
                                        ocr_ms,
                                        frames_skipped,
                                        ocr_runs,
                                    });
                                    ctx_s.request_repaint();
                                }
                                Err(e) => {
                                    let _ = tx.send(WatcherEvent::Error(e));
                                    ctx_s.request_repaint();
                                }
                            }
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(WatcherEvent::Error(e));
                        ctx_s.request_repaint();
                    }
                }

                if last_stats.elapsed() >= Duration::from_secs(1) {
                    let _ = tx.send(WatcherEvent::Stats {
                        scan_ms: tick_start.elapsed().as_millis() as u64,
                        ocr_ms: 0,
                        frames_skipped,
                        ocr_runs,
                    });
                    last_stats = Instant::now();
                }

                let elapsed = tick_start.elapsed();
                let target = Duration::from_millis(interval_ms);
                if elapsed < target {
                    thread::sleep(target - elapsed);
                }
            }
        });
    }

    pub fn stop(&self) {
        if !self.running.swap(false, Ordering::SeqCst) {
            return;
        }
        win_native::stop_speech();
        let beep = self
            .shared_cfg
            .lock()
            .map(|c| c.beep_feedback)
            .unwrap_or(true);
        if beep {
            win_native::play_beep(false);
        }
    }
}

/// Detecta un prefijo de personaje tipo `"Roca: Sácame de aquí"` o `"[Ana] Hola"`.
fn parse_speaker(line: &str) -> (Option<String>, String) {
    let trimmed = line.trim();
    if let Some((prefix, rest)) = trimmed.split_once(':') {
        let name = prefix.trim().trim_matches(|c| c == '[' || c == ']' || c == '-' || c == '•');
        let body = rest.trim();
        let name_len = name.chars().count();
        let valid_name = name_len >= 2
            && name_len <= 24
            && name.split_whitespace().count() <= 3
            && name
                .chars()
                .all(|c| c.is_alphanumeric() || c == ' ' || c == '\'' || c == '.');
        if valid_name && !body.is_empty() {
            return (Some(name.to_string()), body.to_string());
        }
    }
    (None, trimmed.to_string())
}

fn current_hhmmss() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let h = (secs / 3600) % 24;
    let m = (secs / 60) % 60;
    let s = secs % 60;
    format!("{h:02}:{m:02}:{s:02}")
}

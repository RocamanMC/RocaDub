use crate::config::GlossaryRule;
use reqwest::blocking::Client;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

static HTTP_CLIENT: OnceLock<Client> = OnceLock::new();
static TRANS_CACHE: OnceLock<Mutex<HashMap<String, (String, String)>>> = OnceLock::new();

fn client() -> &'static Client {
    HTTP_CLIENT.get_or_init(|| {
        Client::builder()
            .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36")
            .pool_idle_timeout(Duration::from_secs(90))
            .tcp_keepalive(Duration::from_secs(45))
            .timeout(Duration::from_millis(2800))
            .build()
            .unwrap_or_else(|_| Client::new())
    })
}

fn cache() -> &'static Mutex<HashMap<String, (String, String)>> {
    TRANS_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn cache_len() -> usize {
    cache().lock().map(|c| c.len()).unwrap_or(0)
}

pub fn clear_cache() {
    if let Ok(mut c) = cache().lock() {
        c.clear();
    }
}

/// Limpia errores típicos de OCR en videojuegos (ej: '¡' leído como 'i').
pub fn clean_ocr_line(raw: &str) -> String {
    let s = raw.trim();
    if s.is_empty() {
        return String::new();
    }
    let mut out = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        let prev_is_word = i > 0 && chars[i - 1].is_alphanumeric();
        if ch == 'i' && !prev_is_word && i + 1 < chars.len() {
            let next = chars[i + 1];
            if next.is_uppercase() {
                out.push('¡');
                i += 1;
                continue;
            }
            if next == ' ' && i == 0 {
                out.push('¡');
                i += 2;
                continue;
            }
        }
        // Colapsar espacios dobles
        if ch == ' ' && out.ends_with(' ') {
            i += 1;
            continue;
        }
        out.push(ch);
        i += 1;
    }
    out.trim().to_string()
}

/// Normaliza el texto antes de mandarlo al motor TTS español.
pub fn normalize_for_tts(text: &str, target_lang: &str) -> String {
    if !target_lang.starts_with("es") {
        return text.trim().to_string();
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut out = Vec::with_capacity(words.len());
    for w in words {
        if w == "Y" || w == "i" {
            out.push("y");
        } else {
            out.push(w);
        }
    }
    out.join(" ")
}

/// Aplica el glosario personalizado del usuario (insensible a mayúsculas).
pub fn apply_glossary(text: &str, rules: &[GlossaryRule]) -> String {
    if rules.is_empty() {
        return text.to_string();
    }
    let mut result = text.to_string();
    for rule in rules {
        let from = rule.from.trim();
        let to = rule.to.trim();
        if from.is_empty() {
            continue;
        }
        // Reemplazo insensible a mayúsculas por palabra o subcadena
        let lower_res = result.to_lowercase();
        let lower_from = from.to_lowercase();
        if let Some(pos) = lower_res.find(&lower_from) {
            let before_ok = pos == 0
                || !result[..pos]
                    .chars()
                    .last()
                    .map(|c| c.is_alphanumeric())
                    .unwrap_or(false);
            let end = pos + from.len();
            let after_ok = end >= result.len()
                || !result[end..]
                    .chars()
                    .next()
                    .map(|c| c.is_alphanumeric())
                    .unwrap_or(false);
            if before_ok && after_ok && result.is_char_boundary(pos) && result.is_char_boundary(end)
            {
                let mut replaced = String::with_capacity(result.len() + to.len());
                replaced.push_str(&result[..pos]);
                replaced.push_str(to);
                replaced.push_str(&result[end..]);
                result = replaced;
            }
        }
    }
    result
}

/// Similaridad rápida por bigramas (coeficiente de Dice) entre 0.0 y 1.0.
pub fn text_similarity(a: &str, b: &str) -> f32 {
    let al = a.to_lowercase();
    let bl = b.to_lowercase();
    if al == bl {
        return 1.0;
    }
    let ac: Vec<char> = al.chars().collect();
    let bc: Vec<char> = bl.chars().collect();
    if ac.len() < 2 || bc.len() < 2 {
        return if al == bl { 1.0 } else { 0.0 };
    }
    let a_set: HashSet<(char, char)> = ac.windows(2).map(|w| (w[0], w[1])).collect();
    let b_set: HashSet<(char, char)> = bc.windows(2).map(|w| (w[0], w[1])).collect();
    if a_set.is_empty() || b_set.is_empty() {
        return 0.0;
    }
    let common = a_set.intersection(&b_set).count();
    (2.0 * common as f32) / (a_set.len() + b_set.len()) as f32
}

const ES_WORDS: &[&str] = &[
    "el", "la", "los", "las", "de", "del", "que", "qué", "en", "un", "una", "por", "para", "con",
    "no", "es", "son", "está", "esta", "están", "estoy", "como", "cómo", "pero", "más", "muy",
    "ya", "todo", "todos", "tengo", "vamos", "vale", "aquí", "allí", "ahora", "bien", "mal",
    "si", "sí", "yo", "tú", "tu", "mi", "me", "te", "se", "nos", "al", "lo", "le", "les",
    "hola", "amigo", "mierda", "joder", "hostia", "venga", "dime", "mira", "creo", "quiero",
    "puedo", "puede", "hacer", "hasta", "hay", "sin", "sobre", "solo", "sólo", "también",
    "cuando", "cuándo", "donde", "dónde", "quien", "quién", "porque", "nada", "nadie", "nunca",
    "siempre", "gracias", "tío", "tía", "colega", "claro", "bueno", "buena", "voy", "vas", "van",
];

const EN_WORDS: &[&str] = &[
    "the", "is", "are", "was", "were", "am", "be", "been", "you", "your", "you're", "my", "mine",
    "he", "his", "she", "her", "it", "its", "we", "our", "they", "their", "this", "that", "these",
    "those", "what", "where", "when", "who", "why", "how", "with", "for", "from", "not", "don't",
    "can't", "won't", "didn't", "have", "has", "had", "will", "would", "could", "should", "just",
    "like", "know", "think", "want", "need", "going", "gonna", "wanna", "gotta", "fuck", "fucking",
    "shit", "man", "dude", "hey", "yeah", "yep", "nope", "okay", "ok", "right", "here", "there",
    "out", "up", "down", "about", "get", "got", "go", "come", "let", "let's",
];

pub fn is_mostly_spanish(text: &str) -> bool {
    if text
        .chars()
        .any(|c| matches!(c, 'ñ' | 'Ñ' | 'á' | 'é' | 'í' | 'ó' | 'ú' | 'Á' | 'É' | 'Í' | 'Ó' | 'Ú' | 'ü' | 'Ü' | '¿' | '¡'))
    {
        return true;
    }
    let mut es = 0usize;
    let mut en = 0usize;
    for raw in text.split(|c: char| !c.is_alphabetic() && c != '\'') {
        if raw.is_empty() {
            continue;
        }
        let w = raw.to_lowercase();
        if ES_WORDS.contains(&w.as_str()) {
            es += 1;
        }
        if EN_WORDS.contains(&w.as_str()) {
            en += 1;
        }
    }
    es > en || (es >= 1 && en == 0)
}

/// Traduce con caché en memoria + conexión Keep-Alive + cadena de fallback.
/// Devuelve `(texto_traducido, idioma_detectado, proveedor, desde_cache)`.
pub fn translate_fast(text: &str, source_lang: &str, target_lang: &str) -> (String, String, String, bool) {
    let clean = text.trim();
    if clean.is_empty() {
        return (String::new(), source_lang.to_string(), "none".to_string(), true);
    }

    if target_lang.starts_with("es") && source_lang == "auto" && is_mostly_spanish(clean) {
        return (clean.to_string(), "es".to_string(), "Local (ES)".to_string(), true);
    }

    let key = format!("{source_lang}->{target_lang}:{}", clean.to_lowercase());
    if let Ok(c) = cache().lock() {
        if let Some((t, l)) = c.get(&key) {
            return (t.clone(), l.clone(), "Caché".to_string(), true);
        }
    }

    let mut result = try_google_chrome(clean, source_lang, target_lang);
    let mut provider = "Google";

    if result.is_none() {
        result = try_google_gtx(clean, source_lang, target_lang);
        provider = "Google Web";
    }
    if result.is_none() {
        result = try_duckduckgo_mozhi(clean, source_lang, target_lang);
        provider = "DuckDuckGo";
    }
    if result.is_none() {
        result = try_mymemory(clean, source_lang, target_lang);
        provider = "MyMemory";
    }

    if let Some((trans, lang)) = result {
        if let Ok(mut c) = cache().lock() {
            if c.len() > 1500 {
                c.clear();
            }
            c.insert(key, (trans.clone(), lang.clone()));
        }
        (trans, lang, provider.to_string(), false)
    } else {
        (clean.to_string(), source_lang.to_string(), "Sin red".to_string(), false)
    }
}

fn try_google_chrome(text: &str, sl: &str, tl: &str) -> Option<(String, String)> {
    let url = format!(
        "https://clients5.google.com/translate_a/t?client=dict-chrome-ex&sl={}&tl={}&q={}",
        urlencoding::encode(sl),
        urlencoding::encode(tl),
        urlencoding::encode(text)
    );
    let resp = client().get(url).send().ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let val: Value = resp.json().ok()?;
    if let Some(arr) = val.as_array() {
        if let Some(first) = arr.first() {
            if let Some(pair) = first.as_array() {
                let trans = pair.first()?.as_str()?.trim().to_string();
                let lang = pair
                    .get(1)
                    .and_then(|v| v.as_str())
                    .unwrap_or(sl)
                    .to_string();
                if !trans.is_empty() {
                    return Some((trans, lang));
                }
            } else if let Some(s) = first.as_str() {
                let trans = s.trim().to_string();
                if !trans.is_empty() {
                    return Some((trans, sl.to_string()));
                }
            }
        }
    }
    None
}

fn try_google_gtx(text: &str, sl: &str, tl: &str) -> Option<(String, String)> {
    let url = format!(
        "https://translate.googleapis.com/translate_a/single?client=gtx&sl={}&tl={}&dt=t&q={}",
        urlencoding::encode(sl),
        urlencoding::encode(tl),
        urlencoding::encode(text)
    );
    let resp = client().get(url).send().ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let val: Value = resp.json().ok()?;
    let lang = val
        .get(2)
        .and_then(|v| v.as_str())
        .unwrap_or(sl)
        .to_string();
    let mut out = String::new();
    if let Some(parts) = val.get(0).and_then(|v| v.as_array()) {
        for p in parts {
            if let Some(s) = p.get(0).and_then(|v| v.as_str()) {
                out.push_str(s);
            }
        }
    }
    let trans = out.trim().to_string();
    if trans.is_empty() {
        None
    } else {
        Some((trans, lang))
    }
}

fn try_duckduckgo_mozhi(text: &str, sl: &str, tl: &str) -> Option<(String, String)> {
    let url = format!(
        "https://mozhi.aryak.me/api/translate?engine=duckduckgo&from={}&to={}&text={}",
        urlencoding::encode(sl),
        urlencoding::encode(tl),
        urlencoding::encode(text)
    );
    let resp = client().get(url).send().ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let val: Value = resp.json().ok()?;
    let trans = val.get("translated-text")?.as_str()?.trim().to_string();
    let lang = val
        .get("detected-language")
        .and_then(|v| v.as_str())
        .unwrap_or(sl)
        .to_string();
    if trans.is_empty() {
        None
    } else {
        Some((trans, lang))
    }
}

fn try_mymemory(text: &str, sl: &str, tl: &str) -> Option<(String, String)> {
    let src = if sl == "auto" { "Autodetect" } else { sl };
    let url = format!(
        "https://api.mymemory.translated.net/get?q={}&langpair={}|{}",
        urlencoding::encode(text),
        urlencoding::encode(src),
        urlencoding::encode(tl)
    );
    let resp = client().get(url).send().ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let val: Value = resp.json().ok()?;
    let trans = val
        .get("responseData")
        .and_then(|r| r.get("translatedText"))
        .and_then(|v| v.as_str())?
        .trim()
        .to_string();
    if trans.is_empty() || trans.to_uppercase().contains("MYMEMORY WARNING") {
        return None;
    }
    Some((trans, sl.to_string()))
}

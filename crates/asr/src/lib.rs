//! Offline recognizers. Whisper is the multilingual English/Hinglish engine.
//! Vosk is the English streaming comparison, loaded from its native library.
//! Neither engine is allowed to translate or to open a network connection.

use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperState};

pub const MULTILINGUAL_BASE_URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-base.bin";
pub const MULTILINGUAL_BASE_SHA256: &str = "60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe";
pub const MULTILINGUAL_BASE_BYTES: u64 = 147_951_465;

pub struct Recognizer {
    engine: Engine,
}

enum Engine {
    Whisper { state: WhisperState },
    Vosk(Vosk),
}

impl Recognizer {
    pub fn load(model_path: &Path, use_gpu: bool) -> Result<Self, String> {
        if model_path.is_dir() {
            return Ok(Self { engine: Engine::Vosk(Vosk::load(model_path)?) });
        }
        if !model_path.is_file() {
            return Err(format!("Model not found: {}", model_path.display()));
        }
        whisper_rs::install_logging_hooks();
        let mut params = WhisperContextParameters::default();
        params.use_gpu(use_gpu);
        let context = match WhisperContext::new_with_params(model_path, params) {
            Ok(context) => context,
            Err(error) if use_gpu => {
                let mut cpu = WhisperContextParameters::default();
                cpu.use_gpu(false);
                WhisperContext::new_with_params(model_path, cpu).map_err(|_| format!("Couldn't load the speech model ({error})."))?
            }
            Err(error) => return Err(format!("Couldn't load the speech model ({error}).")),
        };
        let state = context.create_state().map_err(|error| error.to_string())?;
        Ok(Self { engine: Engine::Whisper { state } })
    }

    pub fn transcribe(&mut self, pcm: &[f32], hinglish: bool) -> Result<String, String> {
        self.transcribe_in(pcm, if hinglish { None } else { Some("en") })
    }

    /// `None` detects the language and then decodes. `"en"` or `"hi"` forces that language.
    /// Detection-only mode is not used: whisper.cpp returns before decoding when it is set.
    pub fn transcribe_in(&mut self, pcm: &[f32], language: Option<&str>) -> Result<String, String> {
        if pcm.is_empty() {
            return Ok(String::new());
        }
        match &mut self.engine {
            Engine::Whisper { state } => transcribe_whisper(state, pcm, language),
            Engine::Vosk(engine) => {
                if language != Some("en") {
                    return Err("The English Vosk model cannot transcribe Hinglish. Use the multilingual Whisper model.".into());
                }
                engine.transcribe(pcm)
            }
        }
    }
}

fn transcribe_whisper(state: &mut WhisperState, pcm: &[f32], language: Option<&str>) -> Result<String, String> {
    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    let threads = std::thread::available_parallelism().map(|count| count.get().min(4) as i32).unwrap_or(2);
    params.set_n_threads(threads);
    params.set_translate(false);
    params.set_language(language);
    params.set_detect_language(false);
    params.set_no_context(true);
    params.set_print_special(false);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_timestamps(false);
    params.set_suppress_blank(true);
    params.set_temperature(0.0);
    state.full(params, pcm).map_err(|error| error.to_string())?;
    let mut text = String::new();
    for index in 0..state.full_n_segments() {
        if let Some(segment) = state.get_segment(index) {
            text.push_str(segment.to_str().map_err(|error| error.to_string())?);
        }
    }
    Ok(plain_transcript(&text))
}

fn plain_transcript(text: &str) -> String {
    let mut out = String::new();
    let mut skipping = false;
    for ch in text.chars() {
        if ch == '[' {
            skipping = true;
            continue;
        }
        if skipping {
            if ch == ']' {
                skipping = false;
            }
            continue;
        }
        out.push(ch);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

struct Vosk {
    lib: libloading::Library,
    model: *mut std::ffi::c_void,
    recognizer: *mut std::ffi::c_void,
}

impl Vosk {
    fn load(model_path: &Path) -> Result<Self, String> {
        let lib = unsafe { libloading::Library::new(vosk_library()?) }.map_err(|error| format!("Couldn't load libvosk ({error})."))?;
        unsafe {
            let set_log: libloading::Symbol<unsafe extern "C" fn(i32)> = lib.get(b"vosk_set_log_level").map_err(|e| e.to_string())?;
            set_log(-1);
            let new_model: libloading::Symbol<unsafe extern "C" fn(*const i8) -> *mut std::ffi::c_void> = lib.get(b"vosk_model_new").map_err(|e| e.to_string())?;
            let path = std::ffi::CString::new(model_path.to_string_lossy().as_bytes()).map_err(|_| "Model path is not valid.".to_owned())?;
            let model = new_model(path.as_ptr());
            if model.is_null() { return Err("Couldn't load the Vosk model.".into()); }
            let new_rec: libloading::Symbol<unsafe extern "C" fn(*mut std::ffi::c_void, f32) -> *mut std::ffi::c_void> = lib.get(b"vosk_recognizer_new").map_err(|e| e.to_string())?;
            let recognizer = new_rec(model, 16_000.0);
            if recognizer.is_null() { return Err("Couldn't start the Vosk recognizer.".into()); }
            Ok(Self { lib, model, recognizer })
        }
    }

    fn transcribe(&self, pcm: &[f32]) -> Result<String, String> {
        let samples: Vec<i16> = pcm.iter().map(|sample| (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16).collect();
        unsafe {
            let accept: libloading::Symbol<unsafe extern "C" fn(*mut std::ffi::c_void, *const i16, i32) -> i32> = self.lib.get(b"vosk_recognizer_accept_waveform").map_err(|e| e.to_string())?;
            let final_result: libloading::Symbol<unsafe extern "C" fn(*mut std::ffi::c_void) -> *const i8> = self.lib.get(b"vosk_recognizer_final_result").map_err(|e| e.to_string())?;
            for chunk in samples.chunks(4_000) {
                accept(self.recognizer, chunk.as_ptr(), (chunk.len() * 2) as i32);
            }
            let pointer = final_result(self.recognizer);
            if pointer.is_null() { return Err("Vosk returned no result.".into()); }
            let json = std::ffi::CStr::from_ptr(pointer).to_string_lossy();
            let value: serde_json::Value = serde_json::from_str(&json).map_err(|_| "Vosk returned unreadable JSON.".to_owned())?;
            Ok(value.get("text").and_then(|text| text.as_str()).unwrap_or("").to_owned())
        }
    }
}

impl Drop for Vosk {
    fn drop(&mut self) {
        unsafe {
            if let Ok(free) = self.lib.get::<unsafe extern "C" fn(*mut std::ffi::c_void)>(b"vosk_recognizer_free") {
                free(self.recognizer);
            }
            if let Ok(free) = self.lib.get::<unsafe extern "C" fn(*mut std::ffi::c_void)>(b"vosk_model_free") {
                free(self.model);
            }
        }
    }
}

fn vosk_library() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("FLOWTYPE_VOSK_LIBRARY") {
        return Ok(PathBuf::from(path));
    }
    let names = if cfg!(windows) { ["libvosk.dll", "vosk.dll"] } else { ["libvosk.so", "libvosk.so.1"] };
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for name in names { candidates.push(dir.join(name)); }
        }
    }
    for name in names { candidates.push(PathBuf::from(name)); }
    candidates.into_iter().find(|path| path.is_file()).ok_or_else(|| "libvosk was not found. Set FLOWTYPE_VOSK_LIBRARY to the native library.".to_owned())
}

pub fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|err| err.to_string())?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 65_536];
    loop {
        let count = file.read(&mut buffer).map_err(|err| err.to_string())?;
        if count == 0 { break; }
        hasher.update(&buffer[..count]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

pub fn verify_file(path: &Path, expected: &str) -> Result<(), String> {
    let actual = sha256_file(path)?;
    if actual.eq_ignore_ascii_case(expected) { Ok(()) } else { Err(format!("Model check failed. Expected {expected}, found {actual}.")) }
}

pub fn download_pinned(dest: &Path) -> Result<(), String> {
    if dest.is_file() && verify_file(dest, MULTILINGUAL_BASE_SHA256).is_ok() {
        return Ok(());
    }
    if let Some(parent) = dest.parent() { std::fs::create_dir_all(parent).map_err(|err| err.to_string())?; }
    let temp = dest.with_extension("part");
    let response = ureq::get(MULTILINGUAL_BASE_URL).call().map_err(|_| "Couldn't download the speech model.".to_owned())?;
    let mut reader = response.into_body().into_reader();
    let mut file = File::create(&temp).map_err(|err| err.to_string())?;
    std::io::copy(&mut reader, &mut file).map_err(|_| "The speech-model download was interrupted.".to_owned())?;
    file.flush().map_err(|err| err.to_string())?;
    drop(file);
    match verify_file(&temp, MULTILINGUAL_BASE_SHA256) {
        Ok(()) => std::fs::rename(&temp, dest).map_err(|err| err.to_string()),
        Err(error) => {
            let _ = std::fs::remove_file(&temp);
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_detects_a_changed_byte() {
        let path = std::env::temp_dir().join("flowtype-hash-test.bin");
        std::fs::write(&path, b"abc").unwrap();
        let hash = sha256_file(&path).unwrap();
        assert!(verify_file(&path, &hash).is_ok());
        assert!(verify_file(&path, "00").is_err());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn non_speech_markers_are_not_transcript_text() {
        assert_eq!(plain_transcript("  [BLANK_AUDIO]  "), "");
        assert_eq!(plain_transcript("hello [MUSIC] there"), "hello there");
        assert_eq!(plain_transcript("नमस्ते"), "नमस्ते");
    }
}

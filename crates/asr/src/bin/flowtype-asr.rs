use flowtype_asr::{download_pinned, verify_file, Recognizer, MULTILINGUAL_BASE_SHA256};
use flowtype_audio::read_wav_mono16k;
use std::env;
use std::path::Path;
use std::time::Instant;

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let code = match args.first().map(String::as_str) {
        Some("download") => download(arg(&args, "--dest")),
        Some("verify") => verify(arg(&args, "--model")),
        Some("recognize") => recognize(&args),
        _ => {
            eprintln!("Usage: flowtype-asr download --dest FILE | verify --model FILE | recognize --model FILE --wav FILE [--hinglish] [--language CODE] [--gpu]");
            2
        }
    };
    std::process::exit(code);
}

fn download(dest: Option<&str>) -> i32 {
    let Some(dest) = dest else { eprintln!("Missing --dest"); return 2; };
    match download_pinned(Path::new(dest)) {
        Ok(()) => { println!("Verified {}", MULTILINGUAL_BASE_SHA256); 0 }
        Err(error) => { eprintln!("{error}"); 1 }
    }
}

fn verify(model: Option<&str>) -> i32 {
    let Some(model) = model else { eprintln!("Missing --model"); return 2; };
    match verify_file(Path::new(model), MULTILINGUAL_BASE_SHA256) {
        Ok(()) => 0,
        Err(error) => { eprintln!("{error}"); 1 }
    }
}

fn recognize(args: &[String]) -> i32 {
    let (Some(model), Some(wav)) = (arg(args, "--model"), arg(args, "--wav")) else {
        eprintln!("recognize needs --model and --wav");
        return 2;
    };
    let hinglish = args.iter().any(|arg| arg == "--hinglish");
    let gpu = args.iter().any(|arg| arg == "--gpu");
    let language = arg(args, "--language").or(if hinglish { None } else { Some("en") });
    let pcm = match read_wav_mono16k(Path::new(wav)) {
        Ok(pcm) => pcm,
        Err(error) => { eprintln!("{error}"); return 1; }
    };
    let started = Instant::now();
    let mut recognizer = match Recognizer::load(Path::new(model), gpu) {
        Ok(recognizer) => recognizer,
        Err(error) => { eprintln!("{error}"); return 1; }
    };
    let loaded = started.elapsed();
    let decode_started = Instant::now();
    match recognizer.transcribe_in(&pcm, language) {
        Ok(text) => {
            let decode = decode_started.elapsed().as_secs_f64();
            let audio = pcm.len() as f64 / 16_000.0;
            eprintln!("load_ms={} decode_ms={} audio_s={:.3} rtf={:.3}", loaded.as_millis(), (decode * 1000.0) as u128, audio, if audio == 0.0 { 0.0 } else { decode / audio });
            println!("{text}");
            0
        }
        Err(error) => { eprintln!("{error}"); 1 }
    }
}

fn arg<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter().position(|value| value == name).and_then(|index| args.get(index + 1)).map(String::as_str)
}

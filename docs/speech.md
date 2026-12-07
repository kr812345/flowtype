# Speech

Flowtype keeps audio in memory. `Microphone::start` opens a Windows input device and `finish` stops it and returns mono 16 kHz f32 samples. There is no pre-roll and no capture while the value does not exist.

`Recognizer::load` reads a Whisper ggml file, or a Vosk model directory. `transcribe` never translates. Hinglish leaves the language unset so Whisper detects it and then decodes; detection-only mode is not used, because that returns before a transcript exists. Bracketed non-speech markers such as `[BLANK_AUDIO]` are removed. The English-only Vosk model refuses a Hinglish request instead of guessing in English.

The pinned setup model is multilingual Whisper `base` from whisper.cpp commit `5359861c739e955e79d9a303bcbc70fb988958b1`:

- URL: `https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-base.bin`
- SHA-256: `60ed5bc3dd14eea856493d334349b405782ddcaf0028d4b5df4088345fba2efe`
- Size: 147,951,465 bytes

`download_pinned` checks that hash and deletes a mismatch. GPU is optional: a failed GPU load retries on CPU. Vulkan is behind the `gpu` Cargo feature and was not part of the measured CPU run.

```text
cargo run -p flowtype-asr -- recognize --model ggml-base.bin --wav clip.wav --hinglish
```

Set `FLOWTYPE_VOSK_LIBRARY` to `libvosk.so` or `libvosk.dll` before loading a Vosk directory.

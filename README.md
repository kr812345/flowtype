# Flowtype

Dictation for Windows. Focus a text field, press a shortcut, speak, and Flowtype types an editable draft. It does not press Enter and it does not send the message.

It is meant for English and for Hinglish (Hindi mixed with English). Hinglish is kept as spoken. It is not translated into monolingual English, and it is not forced into one script.

Speech runs on the CPU after a one-time model download. A GPU and cloud polishing are optional. Nothing is uploaded unless you turn cloud polishing on and save your own key.

## Use it

Flowtype is a 64-bit Windows app.

1. Install or run `flowtype.exe`.
2. The first launch can download the checked Whisper model (about 148 MB) into `%LOCALAPPDATA%\Flowtype`.
3. Click into a text field.
4. Press **Ctrl+Shift+Space**, speak, and press it again. Escape cancels while it is listening.
5. Read the draft in the Flowtype window. **Copy draft**, **Copy original**, and **Discard** are explicit. The clipboard changes only when you press Copy.

Hold-to-talk is optional. Auto, Neutral, Prompt, Casual, and Professional only tidy phrasing. They do not answer a dictated question or invent a recipient, deadline, or requirement.

A password field, or a field that changed while you were speaking, is left alone. The draft stays in the window so you can copy it. A new line is inserted as Shift+Enter, so a chat composer does not receive a bare Enter.

## Build

From Windows, or from WSL with [cargo-xwin](https://github.com/rust-cross/cargo-xwin) and NSIS (`makensis`):

```text
cargo xwin build --release --target x86_64-pc-windows-msvc -p flowtype-desktop
makensis -DEXE=target/x86_64-pc-windows-msvc/release/flowtype.exe -DOUTPUT=dist/Flowtype-setup.exe packaging/flowtype.nsi
```

The installer is per-user, under `%LOCALAPPDATA%\Programs\Flowtype`. Running the project on Linux prints the requirement and exits. It does not type into Linux windows.

Rust tests for the session, style, and cloud pieces:

```text
cargo test -p flowtype-core -p flowtype-style -p flowtype-cloud
```

On Windows, `flowtype.exe --self-test` types into a window the app itself opened. That check is not insertion into Cursor or a browser.

## Layout

| Path | Role |
| --- | --- |
| `crates/core` | One dictation session. A result can be inserted once. |
| `crates/windows-host` | Global shortcut, field check, insertion, copy. |
| `crates/audio`, `crates/asr` | Microphone and offline Whisper or Vosk. |
| `crates/style` | Local cleanup from the transcript and a style choice. |
| `crates/desktop` | The window: model, microphone, draft, cancel. |
| `crates/cloud` | Optional text-only polish with a key you save yourself. |
| `docs/` | Contracts and the measurement record. |
| `eval/benchmark.py` | Held-out scoring. Audio corpora are not in this repo. |
| `packaging/flowtype.nsi` | Per-user installer script. |

## What was measured

Measured on 6 December 2026 on a 12th-gen Intel i7-12650H laptop, CPU only. The full record is [docs/release.md](docs/release.md).

On 100 English LibriSpeech test-clean clips, Whisper multilingual base had 6.13% word error and Vosk small en-us had 10.12%. Whisper base is the default recognizer. Those times include model load. They are not key-release-to-caret latency.

On 40 Hindi–English MUCS clips, Whisper base was not accurate (about 99% word error against the Devanagari references, and no Devanagari hypotheses). The text formatter still refuses to translate Hinglish or Devanagari when that text is already in the transcript.

Not measured yet: typing into Cursor or a browser chat, whether Shift+Enter stays inside those composers, warm latency, memory, a clean install, GPU acceleration, and any comparison with Wispr Flow.

## Privacy

Recording starts only after the shortcut. Audio stays in memory for that session. The app does not read window titles, URLs, selected text, or the surrounding conversation.

Cloud polish stays off until its checkbox is on and a key has been saved in Windows Credential Manager for the current user. The request goes to `https://api.x.ai/v1/responses` with model `grok-4.7`, `store` set false, and no tools. The body is the transcript and a style line. It has an eight-second deadline and does not retry. A failure leaves the local draft in place. No shared key is built into the app.

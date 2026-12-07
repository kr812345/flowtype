# Desktop

The Windows window is `flowtype.exe`. Onboarding shows the model size, downloads the pinned Whisper model, checks its hash, and loads it. The same window chooses the microphone, Auto or an explicit style, Hinglish detection, hold-to-talk, optional GPU, and optional cloud polish.

Dictation starts only after a safe field snapshot. One worker owns the microphone and recognizer. Cancel drops that audio and ignores a late transcript. The draft stays in the window until Discard or exit. Copy original and Copy draft are explicit. Settings do not store transcripts or the API key.

Build on Windows, or from WSL:

```text
cargo xwin build --release --target x86_64-pc-windows-msvc -p flowtype-desktop
makensis -DEXE=target/x86_64-pc-windows-msvc/release/flowtype.exe -DOUTPUT=dist/Flowtype-setup.exe packaging/flowtype.nsi
```

A non-Windows launch prints the requirement and exits. It does not pretend to type into Linux windows.

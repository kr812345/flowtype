# Release evidence

This page is the measurement record. A green local test run is not a Windows release.

## What is already checked in source
- One session can take one insertion. A field change, an uncertain result, or a late completion cannot replay it.
- Empty recognition cannot replace the previous draft.
- The prompt correction keeps "Don't recommend one" and does not accept "I recommend".
- Browser text without a spoken style stays Neutral.
- Hinglish and Devanagari cleanup does not translate.
- Newlines are planned as Shift+Enter.
- Cloud-disabled polish does not alter text, and the loopback request carries the transcript and style only.

## Recognition benchmark
Measured on 6 Dec 2026 in WSL on this CPU laptop (12th Gen i7-12650H, no discrete GPU), using the debug `flowtype-asr` binary. Each clip was a new process, so the times below include model load. They are file-to-text times, not key-release-to-caret. No Wispr Flow comparison was run.

English, 100 LibriSpeech test-clean read-speech utterances plus one 2-second silence clip:

| Engine | Word error | Silence words | p50 | p95 |
| --- | ---: | ---: | ---: | ---: |
| Vosk small en-us 0.15 | 10.12% | 0 | 1.441 s | 2.153 s |
| Whisper multilingual base | 6.13% | 0 | 2.744 s | 3.138 s |

The Whisper silence clip first came back as the marker `[BLANK_AUDIO]`. That marker is now stripped, and a rerun of the same clip was empty. The 100 speech transcripts were not regenerated; none of them contained a bracket marker, so the 6.13% figure still describes those transcripts. One separate 11.390-second LibriSpeech clip, `5105-28233-0005`, decoded in 2.375 seconds (RTF 0.209) after a 179 ms load. That is one debug clip, not a warm percentile.

Hindi-English, 40 MUCS technical segments. The references are Devanagari with embedded English terms, not Romanized chat Hinglish. Whisper multilingual base, language detected then decoded, no translation:

- Word error against the Devanagari references: 99.47%.
- Hypotheses containing Devanagari: 0 of 40. Empty hypotheses: 2 of 40.
- p50 5.292 s, p95 12.486 s, including model load.
- The first clip was heard as rough Romanization (`Libber Office Impress May 1 Prasthuti Document Banana...`), not as the Devanagari reference. Another clip came back in Arabic/Urdu script while still mentioning LibreOffice. Forcing Hindi on those two clips did not switch them to Devanagari. This is not a passing Hinglish accuracy result.

Default recognizer: multilingual Whisper base. It was more accurate than Vosk on this English read-speech set, and Vosk cannot take a Hinglish request. Spoken Hinglish on the MUCS set is not shown to be accurate. The text formatter still keeps Hinglish and Devanagari it is given instead of translating them.

The optional local Qwen rewrite file failed to load (`token_embd.weight` outside the file). The rule formatter is the path covered by the style tests, including the backup-comparison sentence. A failed model rewrite falls back to that text.

## Windows probe
`cargo xwin check` and `cargo xwin build` for `x86_64-pc-windows-msvc` succeeded. The debug `flowtype.exe` was then run on this machine with `--self-test`. That command does not register the global shortcut. It opens a window it owns, focuses a multiline edit, and inserts `line one` plus the Devanagari character अ. It then focuses a password edit and checks that the field is not safe and that a second insertion into the original field is refused. The process printed `self-test ok` and exited 0.

The release `flowtype.exe` (4.3 MB) printed the same `self-test ok`. `makensis` wrote `dist/Flowtype-setup.exe` (1.5 MB). The installer was not run, so per-user install and uninstall are unmeasured.

That is not insertion into Cursor or a browser composer, and it is not a measurement of key-release latency.

## Not yet measured on a Windows desktop
- Caret insertion in Cursor and a browser AI chat.
- Whether Shift+Enter stays inside those composers rather than only inside the owned probe edit.
- Key-release to editable text, cold start, and peak memory of `flowtype.exe`.
- Installer behavior on a clean Windows account.
- GPU acceleration. This machine has Intel UHD graphics and no discrete GPU. `cargo check -p flowtype-asr --features gpu` stopped because CMake could not find the Vulkan library or glslc. The default build stays CPU-only.
- A paired comparison with Wispr Flow.

Those gaps stay open until someone runs the built Windows app against them. Do not treat WSL compilation or a mocked focus change as that run.

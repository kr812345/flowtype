# Integration contracts

The public state machine is `flowtype_core::Session`. One controller on the UI thread owns it. A worker receives the session ID with every capture or inference command. Native microphone handles need not cross threads. Cancel stops capture and revokes permission for any pending result to insert.

| Phase | Accepted action | Result |
|---|---|---|
| Idle, Delivered, Recoverable | `begin(eligible_target)` | New nonzero ID; Listening |
| Listening | `stop(id)` | Formatting |
| Formatting | `complete(id, draft)` | Ready; both raw and formatted text remain in RAM |
| Ready | `take_delivery(id, current)` | Once only. Equal, eligible field → Attempted; otherwise Recoverable |
| Attempted | `report(id, result)` | Delivered (OS accepted events) or Recoverable (uncertain) |
| Any | `cancel()` / `discard()` | Idle; discard also drops the last draft |

A native snapshot includes foreground HWND, PID and stable UI Automation field identity. App/role are hints, not identity. `safe` must be determined without reading text; an unknown/password field is not eligible. The Windows host performs its own final check: a core comparison is not a substitute for a fresh native query. No app can guarantee atomic foreground delivery via SendInput. Never retry even after a partial failure. The Copy button is the only authorized clipboard write.

Audio is bounded, mono, normalized `f32`, 16 kHz. A recognizer takes an explicitly installed model and returns plain text, never a command. Hinglish requests need multilingual weights, transcription rather than translation, and script-preserving cleanup. The formatter receives only transcript, a manual or auto style, and coarse app/field hints. Cloud enhancement receives only dictated text and style after opt-in. The controller discards late results; the recognizer, formatter and network adapter have **no** target or insertion capability.

`Draft { raw, text }` distinguishes what the recognizer heard from what the formatter proposed. Diagnostics must never format this structure or native speech buffers. Offline-by-default includes failures: missing local weights, silence, disconnected mic, or slow inference do not authorize a network request. No audio or transcript is a test fixture without explicit consent.

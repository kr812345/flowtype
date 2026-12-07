# Style

`format_local` sees the transcript, a style, the executable file name, and the field role. It does not see the conversation, window title, URL, or a selected passage.

Auto uses spoken intent first. A generic browser edit box with no prompt, casual, or professional wording stays Neutral. A manual style wins. Cursor is a Prompt prior only when the words themselves do not establish another style.

Polished styles may apply an explicit "actually just" correction and, for professional English, expand "gonna" or "wanna". They do not translate Hinglish or Devanagari. `safe_rewrite` rejects a result that drops a name, number, Devanagari token, or a "don't recommend" constraint, or that answers with "I recommend". A rejected rewrite falls back to filler removal and punctuation.

`format_with_model` runs a local llama.cpp completion with an eight-second cap. The dictated text is passed as data. The same guard applies, and a timeout or bad exit keeps the local draft.

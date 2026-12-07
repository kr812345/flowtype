# Cloud polish

Cloud polish is off until the checkbox is on and a key has been saved. Saving a key does not send it anywhere. The request goes to `https://api.x.ai/v1/responses` with model `grok-4.7`, `store` false, and no tools. The body contains the transcript and a fixed style line. It does not contain the app name, field, window title, or audio.

The call has an eight-second deadline and does not retry. Any failure, including timeout and a response that fails `safe_rewrite`, leaves the local draft in place. There is no second insertion. The key is stored with Windows Credential Manager for the current user. On any other operating system the storage calls fail closed.

No shared key is built into the app. Tests use a loopback response and do not call xAI.

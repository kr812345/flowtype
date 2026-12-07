# Windows host

`WindowsHost` registers Ctrl+Shift+Space as a toggle, or watches that key for hold-to-talk. Escape is observed only while the desktop session is active; it is not a global hook.

The snapshot uses the foreground window, its process id, the executable file name, and the focused UI Automation element. It requests password, enabled, focusable, control type, process id, and runtime id. Password and unknown protection block capture. Names, values, selected text, titles, and URLs are not requested.

`deliver` compares the window, process, and runtime id immediately before `SendInput`. A newline is Shift+Enter, so a chat composer does not receive a bare Enter. A changed field or an incomplete input count does not retry. `copy_recovery` is the only clipboard write, and only after a Copy button press.

`plan_keys` is covered by a host test. On Windows, `flowtype.exe --self-test` opens an edit it owns, inserts a newline and अ, then refuses a password field and a second insert after focus moves. It does not register the global shortcut. Cursor and browser composers are separate from that probe.

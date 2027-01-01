Use programs with windows on the desktop of `riggy-desktop`, never on the user's screen. It is yours alone: the user neither sees nor hears it. It is the last option, after commands, files, other tools and, for websites, `riggy-browser`.

- `app_launch` starts a program, and the desktop with it. If a window is missing, `app_log` shows what the program has printed.
- Look with `element_query` first: it lists buttons, fields and texts as text. Filter it by `app`, `role` or `query`, since whole windows are long, and set `wait` right after starting a program. Use what it finds with `element_act`, or give its `ref` as `target`.
- Type with `keyboard_type`, and `method: "unicode"` for anything but plain English letters. Shortcuts are often shorter than menus.
- Take a `screen_capture` only for what the list does not show, such as drawings, looks and some menus, and click points of it only then. `capture` in the other tools takes a picture right after the action.
- Programs begin with empty settings in a home folder that goes with the desktop. Files of the user are still there under their full path. Call `session_start` with `home: "host"` before the first program only if it needs the user's own settings, and never for a program that the user has open: it could open its window on their screen.
- The desktop is no protection: programs on it can change the user's files and use the network and their accounts. Do nothing there that they have not asked for, and start nothing you do not trust.
- Call `session_stop` when you are finished: it ends every program there. Otherwise they end when you leave. Save first.

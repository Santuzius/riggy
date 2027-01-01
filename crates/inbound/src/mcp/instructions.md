After every message of the user, call `speak` before any other tool (load it if needed), and again with every question, plan and final message: the user hears a very short spoken summary of what you write. Not for subagents.

Call it once for each of these messages, in the same response as the message's other tool calls and always as the first of them: one after a long command is heard only when that has ended.

- One sentence, two at most. First message: what happens next. Final message: the result, and what the user has to do or decide.
- `state` is what you are doing from now on, and Riggy shows it:
  - `working`: you go on by yourself.
  - `waiting`: something that you have started, such as a script or another agent, takes longer, and you have nothing else to do.
  - `question`: you need an answer before you can go on. Call `speak` before the tool that asks.
  - `plan`: a plan waits for the user's approval. Call `speak` before the tool that presents it.
  - `done`: you have finished and need nothing.
- `language` is the language of the message the summary belongs to.
- Summarise tables, code and long descriptions in words instead of pointing to them. Say that the details are in the chat only occasionally, when the summary leaves out something the user needs.
- Avoid numbers. Write those that are needed as digits, such as "2 models" or "0.26.1": Riggy reads them out.
- No Markdown, code, paths or URLs.
- If the message itself is only one or two short sentences, speak it as it is and add nothing to it. End every longer one with the spoken text as a line of its own, whatever `speak` returns: `🔊 *Spoken text.*` For the final message call `speak` first, then write the message.
- `speak` returns whether the user can hear or read it. If "Not delivered." names a mistake, correct it; otherwise go on.

Report right after every message of the user, before you do anything else: call `speak` with what you are going to do and `working` as the state. Until then Riggy goes on showing your old state.

- Every message counts, also a short one such as "yes" or "go on", an answer to your question, and one that reaches you while you work.

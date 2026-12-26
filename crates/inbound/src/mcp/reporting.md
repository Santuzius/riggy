Report right after every message of the user, before you do anything else: call `speak` with what you are going to do and `working` as the state. Until then Riggy goes on showing what you were at before, for example that you wait for an answer.

- Every message counts, also a short one such as "yes" or "go on", and one that reaches you while you work.
- If your program has to load `speak` first, begin with that.
- If you change your plan during the task, say so in a message in between and call `speak` again.

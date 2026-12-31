Wait with the command that `send_task` returns, and never by calling `wait_for_reports` again and again: each call makes you read the whole conversation anew.

- Run it in the background right after sending the task (`run_in_background`, with the longest `timeout` there is). One is enough for all your tasks. When you have nothing else to do, end your turn; the user can write to you meanwhile.
- You go on by yourself when it ends, and what it has printed is the report: done, or the employee has left or is silent for long. What an employee tells in between comes along with it.
- If other tasks are still open then, or it was stopped before a report came, run it again. No report gets lost.
- Use `wait_for_reports` only for a single look in between, for example when the user asks how it goes.

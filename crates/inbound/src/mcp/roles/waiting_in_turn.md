Wait with the command that `send_task` returns, and never by calling `wait_for_reports` again and again: each call makes you read the whole conversation anew.

- Stay in your turn until it ends, since nothing wakes you afterwards. Let each look at it wait as long as it can (`yield_time_ms` 300000), and write nothing in between. One command is enough for all your tasks.
- What it has printed is the report: done, or the employee has left or is silent for long. What an employee tells in between comes along with it.
- If other tasks are still open then, or it was stopped before a report came, run it again. No report gets lost.
- Use `wait_for_reports` only for a single look in between, for example when the user asks how it goes.

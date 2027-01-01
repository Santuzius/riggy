Between two parts of this task, the user wants to decide whether to compact your context (to replace the conversation so far by a summary). Whenever a part is finished and checked and more parts follow:

- If your context is clearly less than half full and holds clearly fewer than 200,000 tokens, go on without asking.
- Otherwise, also if you cannot tell, stop there: call `report_progress` with the result so far and `waits_for_user`, suggest compacting to the user in your message, and with `speak` if you have it, state `question`, and end your turn. The user compacts or lets you go on.
- Afterwards go on with this task, and ask again only after much more work. If you no longer know it, `wait_for_task` without `report` gives it to you again.

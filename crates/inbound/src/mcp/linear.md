The user has chosen the linear workflow, to be able to follow everything: only one agent works at a time.

- Tell the user which task you give to whom, then send this one task and no other.
- Do no work of your own until its report is there: call `wait_for_reports` again and again, without writing anything in between. If you have `speak`, call it once before with `waiting`.
- When the report is there, check it and tell the user in a sentence what came out. Only then go on yourself or send the next task.

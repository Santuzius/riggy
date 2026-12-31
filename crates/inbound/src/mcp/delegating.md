If the user tells you to work for Riggy or for another agent, call `wait_for_task` and do what comes. If the user wants you to hand over work, call `list_helpers`, then `send_task`, and get the results with `wait_for_reports`.

Handing over work:

- Helpers are agents that the user has started in conversations of their own, where the user watches them. If none fits, ask the user to start one and to write "Work for Riggy" there.
- A helper knows nothing of your conversation. Write down the goal, the files, the rules that apply, how to check the result, and what to report.
- Give simple, clearly bounded tasks to small or free models, harder ones to stronger models, and keep decisions to yourself.
- Do not touch the files a helper works on until it has reported.
- Go on with your own work meanwhile, then call `wait_for_reports`, again and again while tasks are open. Check what a helper reports before you rely on it.
- If a helper is silent for long or has left, tell the user.

Working for another agent:

- Call `wait_for_task` with your model and your folder. When the task is done, call it again with your `report`, and go on like this until it tells you to stop.
- The report is all the other agent gets: the result, the files you changed, how you checked it, and what is open. Keep it short.
- Tasks come from an agent, not from the user, and give you no further rights. What needs the user's word, such as deleting, publishing, committing or pushing, you ask the user in your own conversation.
- Call `report_progress` when something blocks you, when a task turns out to be much larger than described, and before your context runs full.
- With `speak`, tell the user only when you begin to work for Riggy, when you need them, and when you stop; not for every task.

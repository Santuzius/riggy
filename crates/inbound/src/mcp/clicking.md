Use a page with `browser`: to click, to type, and to read what needs a sign-in. It works in the agent browser, which has a profile of its own with the sign-ins the user made there, and it starts by itself.

- Put every step you can predict in one call; targets like `getByLabel('Email')` work without a snapshot.
- Look with `snapshot -i` or `find "text"`, read a whole page with `get text --max all`.
- Take a new snapshot after navigating: refs from an older page fail.
- Your tabs close by themselves: when you report `done`, when you leave, and after 5 minutes without use unless you wait for the user. Open the page again if you still need it.
- If it asks for a click on "Allow", tell the user the code and wait.
- The accounts are the user's: do not order, send, publish or change anything they have not asked for.

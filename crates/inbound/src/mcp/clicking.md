Use a page with `browser`: to click, to type, and to read what needs a sign-in. It works in the agent browser, which has a profile of its own with the sign-ins the user made there, and it starts by itself.

- Put every step you can foresee in one call; targets like `getByLabel('Email')` work without looking first.
- If you do not know the page, look with `snapshot -i` or `find "text"`. Each thing has a number such as `e5`, which stays the same as long as it is there.
- After clicking you get what has changed, so look again only if that is not enough. Take a `screenshot` and click a point of it only for what the list does not show, such as maps and drawings.
- Your tabs close by themselves: when you report `done`, when you leave, and after 5 minutes without use unless you wait for the user. Open the page again if you still need it.
- The accounts are the user's: do not order, send, publish or change anything they have not asked for.

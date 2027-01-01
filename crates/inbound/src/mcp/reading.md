Read web pages and PDF files with `read_page`. It works invisibly and without the user's sign-ins; only if a website lets nobody in there, Riggy tries the agent browser by itself. Use `browser: "agent"` only for what needs a sign-in.

- Read its notes: they say what the text lacks. `(picture 3)` in the text is a picture that you can see in part 3 with `as: "picture"`. If the text may be incomplete, look at the page that way too.
- For a single fact in a long page use `find` instead of reading part after part.
- With plugins, which the user can download in Riggy's settings, some websites come as tables with everything that is in them, such as Geizhals (products, filters and offers) and the job portals of employers. Filter such a list by its address, as the text says. To find an employer's jobs, look on its website with `find: "jobs|karriere|career|stellen"` and read on from there; a note names the whole list if a known portal is behind it.
- Between two pages of one website Riggy waits a moment for all agents together, so ask for everything you need at once with `addresses`.

---
name: untangle
description: "Finds what a codebase wrote twice: markup written again instead of made a component, and functions that were copied and drifted apart. Use when asked to deduplicate, find un-reused or rebuilt components, find or consolidate copied functions, find functions that do the same job with different code, check whether a helper exists before writing one, look for a fix that one copy missed, or clean up repeated code. Also maps what depends on what, for breaking import cycles and holding layers in CI, and checks whether AGENTS.md and README still name code that exists."
---

# Untangle

`untangle` finds what a codebase wrote twice. Its findings are candidates: you decide which are real by reading the code, then change only those. It never edits the repository.

If the command is missing, ask before installing it: `cargo install --git https://github.com/grantnegri/untangle` (Rust 1.88+). `copies` and `report` also need Node, and fetch a pinned `jscpd` the first time.

## Start with what the person wants

- **They want to see the state of the code:** run `untangle`, give them the page it writes, and name the two or three components or copies you would start with and why. Bring up layers or names only if they asked or a merge depends on them. Change nothing.
- **They ask about one kind of problem, or several in order:** run those commands with `--json` and follow their sections below. The page is not needed.
- **They want the codebase cleaned up:** show them the page first and agree on a first batch. Take one finding, or one family of findings, per change, so each can be reviewed and undone alone.

Before editing, read the repository's own rules, and check that nobody else is changing the same files. If the output is full of vendored, generated or archived code, run again with `--skip PATTERN`. To keep that for next time, put `skip PATTERN` lines in `untangle.txt`.

In the JSON, `apart` is null or the reason a finding is often fine, `least` is how alike the two least alike copies are (1 means the same structure), `removable` is the lines or elements that would go if one copy stayed, and `spread` is how many folders lie between the furthest two.

## Decide whether copies belong together

Ask one question of every finding: **when one of these changes, must the others change for the same reason?**

- **Yes:** make them one.
- **No:** leave them, however alike they look. Two screens that happen to match today, frozen versions, templates that must stand alone, and packages that should not depend on each other are all good copies.
- **Unsure:** look at `git log -L START,END:FILE` for each copy. Copies that were fixed together, or where one missed a fix, belong together.

Merging the wrong things costs more than a copy. If the shared version would need a flag for each caller, or its name would need an "and", leave the copies and say so. Findings marked "often fine" are usually fine and come last. Among them, `small, with different names` can still hold a helper that was written again under another name, so skim those names when you look for repeated helpers.

## Components: `untangle components --json`

`repeated` lists the same markup in several places. `whole` marks a place that is everything its component draws, so that component can go.

1. Search for an existing component first, under other names too. Read its props, variants and the classes it adds before you use it. If there is none, make one where the design system lives, and pass in what differs. Prefer `children` and a few props to one flag per screen.
2. Replace every place in the finding, not only the first two, and delete what is no longer used.
3. Look at the changed screens in every state you touched. A test that passes does not show that spacing or focus changed.

`bypassed` is null unless you add `--by-hand`. It then lists plain elements, such as a `<button>`, written where the project has a component. Most are right as they are, so use it only when asked who skips a component. For each place, choose one: use the component as it is; add a variant, when several places need the same one; or leave the plain element. Clickable cards, custom controls and inputs inside a larger widget usually stay.

## Functions: `untangle copies --json`

`files` lists pairs of files with several functions in common, and `families` lists each function.

1. Look at the copies with `unimported: true` first. No file imports the file they are in, and another copy would be left, so deleting one side may be the whole fix. Settle that before asking whether the copies must change together:
   - Check that the file is really unused. Search the whole repository for its name and its exported names, settings, scripts, CI and docs included. Look for folders that are loaded as a whole and for names put together at run time, and see whether it is published for others to import. `git log -- FILE` often shows what replaced it, or that it is new and not wired up yet.
   - If it is unused, compare it with the copy that stays, so a fix that only the unused one has is not lost. Then propose deleting it, and delete it if you were asked to clean up.
   - If it is used after all, or you can't tell, treat it like any other copy and say what you found.
   - The mark covers the whole file. A used file can still hold one function nobody calls, and that is not marked. `importedBy: 0` without the mark has its reason beside it: `maybeLoaded` says how the file may run, and `importedByTests` above 0 means either a test helper or code that only its test keeps alive. `null` means imports in that language are not read.
2. Then take `files`. Two files that share many functions are often one file copied whole, so diff the whole files: a function that drifted too far to be listed still shows there. Then search the repository for the function's name, which finds versions that were rewritten.
3. Diff the copies. In an `edited` family, explain every difference: on purpose, or a fix that one copy missed? A missed fix is a bug even where the copies must stay apart. Carry it over with its test if you were asked to fix things, and report it either way. In a `same shape` family, compare the values too: `5.0` in one and `14.0` in the other may be the whole point.
4. Keep one copy in the lowest place every caller can already reach. If that place does not exist, or the merge would make two packages depend on each other, leave the copies apart and say what a shared place would take.
5. Turn real differences into parameters, switch every caller, delete the rest, and run the tests that cover the callers.

A short function with one changed line can fall below the default. Use `--alike 0.7` to look for those; expect more noise.

## The same job with different code: `untangle inventory --json`

`copies` compares how code is built, so it misses two functions that do one job in two ways. The inventory lists every top-level function and component as facts: name, signature, file, first and last line, doc comment, and `exported`, whether other files can use it. Private ones are listed because a helper nobody else can import is often written again. The JSON has one entry a line. It makes no claim about which belong together. That is your judgement, so say so when you report it.

**To find them, when asked to look for duplicates beyond `copies`:**

1. Save the list to a file outside the repository, and read all of it. `untangle inventory --all` prints the same list in less than half the space, grouped by file, with the first line of each doc comment. If it is still too long, read it one area at a time, and search it across areas for each kind of job you meet. Names that appear in several files are a quick start, but most pairs have different names.
2. Group by the job, not the name. Compare what goes in, what comes out and what the doc comment says, and think of the other words for it: format, render, to string; fetch, load, get. Jobs that are often written twice are dates and money, slugs and ids, paths and URLs, retries, debouncing, grouping and sorting, parsing and validating, reading settings, and error text.
3. Open every function in a group before you report it. Compare edge cases: empty input, rounding, time zones, errors. Drop the group if they only sound alike.
4. Report each group with its places, what differs, and which one you would keep. Then ask the question from the top of this page. A difference may be a bug in one of them. If the one to keep has `"exported": false`, merging means exporting it, or moving it to a place every caller can reach.

Methods, functions inside objects, and functions inside other functions are not in the list. Search the code for those.

**Before you write a new helper,** in any task in this repository, look in the inventory first. Search it for the job in several words, and for the types that go in and out: `untangle inventory --json | grep -iE 'slug|kebab|urlsafe'`. Open what comes close. Use it if it fits, exporting it first if it is private to its file, extend it if the new case belongs to the same job, and write a new one only if neither is so.

## Also: layers, `untangle layers --json`

Use this when the question is what depends on what, or where a merged copy can live so that every caller reaches it.

A loop means none of its parts can be understood, tested or changed alone. The tool marks the lightest links that run against the rest as `backwards`. That is a guess from counts, so check it against what the parts are for.

To turn a link round, take the first that fits:

1. Move the thing being used down, when it needs nothing from where it lives now.
2. Pass it in from above, as an argument or a callback.
3. Move the code that uses it up.
4. Merge the two parts, when they always change together.

`edges` point at `units` by number, and `way` is the route back that makes the loop. A link marked `typesOnly` is gone at run time but still ties the two parts together. Moving the type down is usually enough.

To keep layers once they are right:

1. Run `untangle layers --propose` and save what it prints as `untangle.txt`. Merge its ranks into the few layers the owner means, and name them. The names and the order are the owner's decision, so show them before you rely on them.
2. The draft ends with an `allow FROM -> TO FILES` line for each link that runs against the order today. After changing the layers, run `untangle layers --check` and bring those lines up to date, each with `# why`. The number may only go down.
3. Put `untangle layers --check` in CI, and link `untangle.txt` from the repository's agent instructions.

## Also: names, `untangle names --json`

`gone: true` means the code had that name when a line using it was written. `near` lists names in today's code that contain it or that it contains, often what it was renamed to. If they don't settle it, `git log -S NAME -- FOLDER` finds the change that dropped it; without a folder that can take minutes. Then fix the sentence, not only the word: the instruction around it may be out of date too. If nothing replaced it, delete the instruction.

`gone: false` means the name was never in the code. It is usually another tool's name or an example. Read it, and fix it only if it is wrong. Leave dated records as they are.

## Finish

Run the same command again and compare. Report what you merged and what you left with the reason, any missed fix you found, the checks you ran, and what you could not check.

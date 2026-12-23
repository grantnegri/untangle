---
name: untangle
description: "Find and fix code that was written again instead of reused, parts of a codebase that depend on each other both ways, and docs that name code which is gone, and keep any of it from getting worse. Use when asked for a structure or technical debt audit, whether the code is getting messier, to deduplicate, find un-reused or rebuilt components, consolidate copied functions, untangle or deconvolute a codebase, map or enforce layers, break import cycles, or check that AGENTS.md and README still match the code."
---

# Untangle

`untangle` finds candidates. You decide which are real by reading the code, then change only those. It never edits code. The one file it can write in the repository is `untangle-baseline.json`, and only with `untangle drift --accept`.

If the command is missing, ask before installing it: `cargo install --git https://github.com/grantnegri/untangle` (Rust 1.88+). `copies` and `report` also need Node, and fetch a pinned `jscpd` the first time.

## Start with what the person wants

- **They want to see the state of the code:** run `untangle`, give them the page it writes, and name the two or three findings you would start with and why. Change nothing.
- **They ask about one kind of problem, or several in order:** run those commands with `--json` and follow their sections below. The page is not needed.
- **They ask whether it is getting worse, or want an audit they can repeat:** use `untangle drift`, below.
- **They want the codebase cleaned up:** show them the page first and agree on a first batch. Take one finding, or one family of findings, per change, so each can be reviewed and undone alone.

Before editing, read the repository's own rules, and check that nobody else is changing the same files. If the output is full of vendored, generated or archived code, run again with `--skip PATTERN`. To keep that for next time, put `skip PATTERN` lines in `untangle.txt`.

In the JSON, `apart` is null or the reason a finding is often fine, `least` is how alike the two least alike copies are (1 means the same structure), `removable` is the lines or elements that would go if one copy stayed, and `spread` is how many folders lie between the furthest two.

## Decide whether copies belong together

Ask one question of every finding: **when one of these changes, must the others change for the same reason?**

- **Yes:** make them one.
- **No:** leave them, however alike they look. Two screens that happen to match today, frozen versions, templates that must stand alone, and packages that should not depend on each other are all good copies.
- **Unsure:** look at `git log -L START,END:FILE` for each copy. Copies that were fixed together, or where one missed a fix, belong together.

Merging the wrong things costs more than a copy. If the shared version would need a flag for each caller, or its name would need an "and", leave the copies and say so. Findings marked "often fine" are usually fine; read them last.

## Components: `untangle components --json`

`bypassed` lists plain elements written where the project has a component. `repeated` lists the same markup in several places. `whole` marks a place that is everything its component draws, so that component can go.

1. Read the component before any place that skips it: its props, variants and the classes it adds.
2. For each place, choose one: use the component as it is; add a variant, when several places need the same one; or leave the plain element. Clickable cards, custom controls and inputs inside a larger widget are usually right as they are.
3. For repeated markup, search for an existing component first, under other names too. If there is none, make one where the design system lives, and pass in what differs. Prefer `children` and a few props to one flag per screen.
4. Replace every place in the finding, not only the first two, and delete what is no longer used.
5. Look at the changed screens in every state you touched. A test that passes does not show that spacing or focus changed.

## Functions: `untangle copies --json`

`files` lists pairs of files with several functions in common, and `families` lists each function.

1. Start with `files`. Two files that share many functions are often one file copied whole, so diff the whole files: a function that drifted too far to be listed still shows there. Then search the repository for the function's name, which finds versions that were rewritten.
2. Diff the copies. In an `edited` family, explain every difference: on purpose, or a fix that one copy missed? A missed fix is a bug even where the copies must stay apart. Carry it over with its test if you were asked to fix things, and report it either way. In a `same shape` family, compare the values too: `5.0` in one and `14.0` in the other may be the whole point.
3. Keep one copy in the lowest place every caller can already reach. If that place does not exist, or the merge would make two packages depend on each other, leave the copies apart and say what a shared place would take.
4. Turn real differences into parameters, switch every caller, delete the rest, and run the tests that cover the callers.

A short function with one changed line can fall below the default. Use `--alike 0.7` to look for those; expect more noise.

## Layers: `untangle layers --json`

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

## Names: `untangle names --json`

`gone: true` means the code had that name when a line using it was written. `near` lists names in today's code that contain it or that it contains, often what it was renamed to. If they don't settle it, `git log -S NAME -- FOLDER` finds the change that dropped it; without a folder that can take minutes. Then fix the sentence, not only the word: the instruction around it may be out of date too. If nothing replaced it, delete the instruction.

`gone: false` means the name was never in the code. It is usually another tool's name or an example. Read it, and fix it only if it is wrong. Leave dated records as they are.

## Getting worse: `untangle drift`

"Refactor until it's clean" has no finish line, and the agent doing the work decides when to stop. This gives every refactor a number to move. It counts checks switched off in the code, files behind backwards links and, with `--copies`, the lines that one shared function would save. It exits with 1 when one of them has risen since `untangle-baseline.json`.

It also lists the longest files, the widest folders and the folders that change together, and fails on none of them. A file isn't bad at 500 lines and worse at 501, and a limit somebody made up gets obeyed or gamed.

- **First time:** nothing can have risen yet. Show the person the counts, then save them with `--accept` and commit the file. Put `untangle drift` in CI to keep the gate.
- **When a count rose:** find the commit and the reason. If the author copied a neighboring file, fix that file first, or it will be copied again.
- **Choosing what to fix:** rank by how much a count would fall, whether people use that code every day, and what the change costs. If the person asked only for an audit, stop at a short list: the files, every caller, the simplest fix, and how you would show that nothing changed.

Then fix one thing at a time, and land each before you start the next:

1. If no test covers what will move, write one and see it pass on the old code.
2. Look for callers that the import graph can't see: computed imports, routes, package scripts, scheduled jobs, configuration and docs.
3. Change every caller, delete the old version, and add the check that stops it coming back, all in one change.
4. Keep bugs separate. If behavior would change, it is a bug fix or a product decision, so give it its own commit or ask.
5. Count again. The number you aimed at should fall and no other should rise. Then run `--accept` and commit.

Some changes only fool the counter:

- A file split into helpers that import back from it is still one file, now with a loop.
- Imports sent through an index file still form the loop they formed before.
- A copy edited until it no longer matches is still a copy. When copied lines fall, something should have been deleted.
- A finding silenced on its line has been moved, not fixed.

The counts come from text, so a switch named inside a string counts too. A steady count says that the structure isn't getting worse, not that the design is right.

## Finish

Run the same command again and compare. Report what you merged and what you left with the reason, any missed fix you found, the checks you ran, and what you could not check.

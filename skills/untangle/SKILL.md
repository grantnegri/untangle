---
name: untangle
description: "Finds what a codebase wrote twice: markup written again instead of made a component, and functions that were copied and drifted apart. Use when asked to deduplicate, find un-reused or rebuilt components, find which existing component to use before building any UI, see which components could be combined, find or consolidate copied functions, find functions that do the same job with different code, check whether a helper exists before writing one, look for a fix that one copy missed, or clean up repeated code. Also maps what depends on what, for breaking import cycles and holding layers in CI."
---

# Untangle

`untangle` finds what a codebase wrote twice. Its findings are candidates: you decide which are real by reading the code, then change only those. It never edits the repository.

If the command is missing, ask before installing it: `cargo install --git https://github.com/grantnegri/untangle` (Rust 1.88+). `copies` and `report` also need Node, and fetch a pinned `jscpd` the first time.

## Start with what the person wants

- **They want to see the state of the code:** run `untangle`, give them the page it writes, and name the two or three components or copies you would start with and why, after reading them. Bring up layers only if they asked or a merge depends on them. Change nothing.
- **They ask about one kind of problem, or several in order:** run those commands with `--json` and follow their sections below. The page is not needed.
- **They want something built on screen, or ask whether a component for it exists:** follow "Before you build any UI".
- **They ask which components could be combined:** follow "Which components could be one".
- **They want the codebase cleaned up:** show them the page first and agree on a first batch. Take one finding, or one family of findings, per change, so each can be reviewed and undone alone.

Before editing, read the repository's own rules, and check that nobody else is changing the same files. If the output is full of vendored, generated or archived code, run again with `--skip PATTERN`. To keep that for next time, put `skip PATTERN` lines in `untangle.txt`.

In the JSON, `apart` is null or the reason a finding is often fine, `least` is how alike the two least alike copies are (1 means the same structure), `removable` is the lines or elements that would go if one copy stayed, and `spread` is how many folders lie between the furthest two.

## Decide whether copies belong together

Ask one question of every finding: **when one of these changes, must the others change for the same reason?**

- **Yes:** make them one.
- **No:** leave them, however alike they look. Two screens that happen to match today, frozen versions, templates that must stand alone, and packages that should not depend on each other are all good copies.
- **Unsure:** look at `git log -L START,END:FILE` for each copy. Copies that were fixed together, or where one missed a fix, belong together.

Merging the wrong things costs more than a copy. If the shared version would need a flag for each caller, or its name would need an "and", leave the copies and say so. Findings marked "often fine" are usually fine and come last. `small, with different names` marks five or more places that follow one pattern. Skim those names too when you look for repeated helpers, because one may still have been written again under another name.

**Copies made on purpose don't go in the findings.** Look for them before you group anything: a second version kept beside the first (`.production`, `legacy`, `old`), a set of design variants to choose from, a sandbox, a devtool or a demo that rebuilds the product's parts. The folder names, a README or the commit that made them usually say so. Mention all of them together in one line, with where they are and how many groups you left out. Two copies inside one such place, or one that missed a fix, can still be findings.

## Components: `untangle components --json`

`repeated` lists the same markup in several places. `whole` marks a place that is everything its component draws, so that component can go. `sameName` lists components that share a name and about half of what they draw or of their props, but not the same markup, private ones among them, with `props`, `draws` and `usedIn` for each. `onePackage` is false when each is in another package, so merging them needs a place both can reach. `sameNameFolders` lists folders that share many component names, often a kit that was copied whole: look at the folders, and report each set as one finding or none. A shared name is only a reason to look: read them, and ask what each is to the person at the screen.

1. Search for an existing component first, under other names too. Read its props, variants and the classes it adds before you use it. If there is none, make one where the design system lives, and pass in what differs. Prefer `children` and a few props to one flag per screen.
2. Replace every place in the finding, not only the first two, and delete what is no longer used.
3. Look at the changed screens in every state you touched. A test that passes does not show that spacing or focus changed.

`bypassed` is null unless you add `--by-hand`. It then lists plain elements, such as a `<button>`, written where the project has a component. Most are right as they are, so use it only when asked who skips a component. For each place, choose one: use the component as it is; add a variant, when several places need the same one; or leave the plain element. Clickable cards, custom controls and inputs inside a larger widget usually stay.

## Before you build any UI

Do this in any task that adds something to a screen. The person may not know that a component exists, or what it is called, so don't wait for them to name one.

1. Say in plain words what will be on the screen and what it does, without naming a component: "a small box that opens next to a button and closes when you click elsewhere".
2. Look for one that exists. Ordinary search finds most: search the code, and the folder where the design system lives, with several words for the same thing: `popover|dropdown|menu|tooltip|flyout|hovercard`. `untangle inventory --components --json` is another way in, useful when you don't know the names or where to look. It has one component a line: `name`, `signature`, `props`, `draws`, `usedIn` (files that use it), `usedAt` (one of them) and `doc`. Save it outside the repository and search it with the same words. Search `draws` and `props` too, because a name can mislead: `onOpenChange`, `anchor` and `side` point to something that opens beside something else.
   - `draws` is an outline. `a>(b+c)` is an `a` around a `b` and a `c`, `b*3` is three in a row, and ` | ` stands between parts drawn at different times.
   - In `props`, `?` marks an optional one, and `...Name` stands for all that a type from elsewhere adds. `null` means the code does not say.
3. Open the closest few, and `usedAt` for each. Prefer one that is `exported`, sits where the design system lives and has a high `usedIn`. A `usedIn` of 0 can mean a page that a framework loads, a component nobody uses, or one of another package.
4. Before you write any UI code, tell the person what you found: what exists, what it is called, what it looks like in plain words, and a short example taken from `usedAt`. Then use it. If it nearly fits, say what is missing and whether a prop or a variant would do. Build a new one only when nothing fits, out of the parts that do exist, and say what you looked for.

## Which components could be one

Markup can differ and look the same on the screen, or match and do different jobs. The code settles most of this. Pictures come second: they show what differs to the eye, and make a suggestion easy to judge.

1. **Find candidates.** Read `untangle inventory --components --all` and group components by what they are to a person: boxes that open, rows in a list, badges, empty states, headers. Similar `draws`, similar `props` and different names are the signs. Keep the private ones (`exported: false`) in: they are most of what gets written twice. Add the groups from `untangle components --json`, `sameName` too. With `--all` the text has whole outlines; without it, `…` marks a line cut short. Set copies made on purpose aside first, as above. Pick a few groups, those used in most files first, and not the whole list.
2. **Read them and sort each group:** these could be one, this one should use that existing component, or these only look alike. Compare props, states, keyboard use, focus, labels for screen readers, and small screens. Look at how each is used in the app. See in `git log` who changes each and why, and ask the question from the top of this page. A difference in keyboard or focus behaviour is often a fault in one of them: report it, whether or not they are merged.
   - Mark each group sure or unsure. Sure means that you read every place and can say in one sentence what job they all do.
   - Look closer at the unsure ones before you report anything: open the screens that use them, their history, and a picture where step 3 allows one. Each becomes sure or is dropped. If some stay unsure, leave them out of the findings and say how many.
3. **Look at the groups you would merge,** at unsure ones that a picture could settle, and at any the person asks to see. Skip the rest. Look at them in the running app, not drawn one by one.
   - **Ask for the address of a running frontend,** ideally a local dev server with example data. Don't install, build or start anything for this. With no address, or no browser tool to open it with, judge from the code and say so.
   - **Go to the screens where they appear.** `usedAt` leads there: follow it upwards through the code until you reach a page and its route. Open menus, tabs and dialogs on the way if one sits behind them. Find the component by the words, roles and classes in its markup, since its name may not be on the page.
   - **Only look.** Don't save, send, delete or submit anything, and don't press a button when you can't tell what it does. If a page asks for a sign-in, ask the person to sign in, and never ask for their password.
   - Compare them at the same width and theme where you can, in the states you can reach without changing data: open, focused, disabled, empty.
   - Keep a list of the ones that never showed up on the screens you opened. Those are judged from the code only. Never describe how something looks that you did not see.
4. **Check what a picture suggests against the code** before you change your mind. A row of filters and a row of links can look the same and work differently, and example data can show a component in a way real use never does. What pictures are good for is small differences to settle before a merge, such as one that starts open and one that starts closed, and versions that visibly clash.
5. **Show each sure suggestion** with the places, what differs, what to use instead, what you could not check, and the pictures if there are any. Mark which parts you saw and which you read from code, and name the components that never showed up on a screen. Change nothing until told to.

## Functions: `untangle copies --json`

This is a list of candidates, not of findings: many are built alike and have nothing to share. **Read every copy before you report it, and report only those you are sure of,** where you can say in one sentence what job they share and why they must change together. Look closer at the unsure ones, or leave them out and say how many.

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

`copies` compares how code is built, so it misses two functions that do one job in two ways. The inventory lists every top-level function and component as facts: name, signature, file, first and last line, doc comment, and `exported`, whether other files can use it. Private ones are listed because a helper nobody else can import is often written again. The JSON has one entry a line. It makes no claim about which belong together. That is your judgement, so say so when you report it. Test files are left out on purpose, helpers and fixtures included: tests repeat themselves to stay readable. Don't search them yourself unless the person asks for that.

**To find them, when asked to look for duplicates beyond `copies`:**

1. Save the list to a file outside the repository: `untangle inventory --json > FILE`. On a large repository it is far too long to read in one go, and reading it that way misses most groups. **Take one kind of job at a time, across the whole repository,** and finish it before the next: dates and times, money and numbers, paths and URLs, slugs and ids, retries and timeouts, error text, parsing and validating, reading settings, grouping and sorting, strings and escaping. Then add the kinds this project is about.
2. For each kind, search names, signatures and doc comments with many words for it, in every folder: for dates `date|time|ago|elapsed|duration|relative|format.*(day|hour)`, without look-alikes such as `update` and `validate`. Print only name, file, line and the start of the signature, so the matches fit on a few pages, and read them all. Pass over functions that only return a fixed value, icons, and ones that only load a module (`lazy(() => import(…))`). Set copies made on purpose aside, as above.
   Then group by the job, not the name. Compare what goes in, what comes out and what the doc comment says, and think of the other words for it: format, render, to string; fetch, load, get. Most pairs have different names.
3. Open every function in a group before you report it. Compare edge cases: empty input, rounding, time zones, errors. Drop the group if they only sound alike, and also when:
   - the places already call one shared function, so each is a thin wrapper around it;
   - each is a single expression;
   - the code was ported from another library and is kept close to it. A comment, a license or the names usually say so.

   Report the ones you are sure of; look closer at the others first, or leave them out and say how many.
4. Say which kinds of job you went through, since others were not looked at. Report each group with its places, what differs, and which one you would keep. Then ask the question from the top of this page. A difference may be a bug in one of them. If the one to keep has `"exported": false`, merging means exporting it, or moving it to a place every caller can reach.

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

## Finish

A repository's own guides may still name a function you merged or deleted. If `jit-doc-tree` is installed, `jit-doc-tree names` lists the code names in `AGENTS.md`, `README.md` and similar files that the code no longer has. Otherwise search the guides for each name you removed.

Run the same command again and compare. Report what you merged and what you left with the reason, any missed fix you found, the checks you ran, and what you could not check.

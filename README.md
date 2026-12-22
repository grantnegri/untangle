# untangle

Finds code that was written again instead of reused, parts that depend on each other both ways, and docs that name code which is gone.

Some of this is hard to see from inside a codebase. Nobody opens two settings screens side by side to notice they are the same screen, and a fix made in one copy of a function says nothing about the other. `untangle` puts the copies next to each other and shows which lines differ. A skill teaches your coding agent how to decide which ones to merge.

## Try it

Needs [Rust](https://rustup.rs) 1.88+. Checking functions also needs Node.

```bash
cargo install --git https://github.com/grantnegri/untangle
```

In your repository:

```bash
untangle
```

It writes one HTML page and prints where it is. It changes nothing in your repository and runs none of its code.

To have your agent work through what it finds, add the skill:

```bash
npx skills add grantnegri/untangle
```

> Use the untangle skill to show me what this codebase wrote twice. Start with the components, and don't edit anything yet.

## What it finds

The examples below are parts of its real output on a small shop project.

### Components nobody reused

```text
$ untangle components
Written by hand, though a component exists
  Button is used 2 times in 2 files; <button> is written by hand 1 time
      src/screens/Cart.tsx:5  Cart

The same markup in several places
  6 elements × 2, the same structure  <section>
      src/screens/EmailSettings.tsx:4  EmailSettings (all of it)
      src/screens/SoundSettings.tsx:4  SoundSettings (all of it)
```

It reads TSX and JSX and compares tags, attributes, class names and nesting. The words on the screen don't count, so two screens match even when they say different things.

### Functions written more than once

```text
$ untangle copies
  10 lines  orderTotal, cartTotal × 2, edited, at least 80% alike
      src/cart/store.ts:2
      src/rules/discount.ts:2
```

These two add up a cart. One skips removed items and the other doesn't. The page shows both with that line marked.

Files that hold several of the same functions are listed first, as a pair. That is often one file that was copied whole.

[jscpd](https://github.com/kucherenko/jscpd) compares the functions, in 15 languages. `untangle` runs a pinned version, groups its pairs into families, and sorts them by how many lines would go.

### Parts that depend on each other both ways

```text
$ untangle layers
  Loop of 3: cart, rules, ui
  Lightest side of each loop. That is a guess at which way was meant:
    ui -> cart in 1 file, against cart -> rules -> ui
      src/ui/price-tag.tsx:1 uses src/cart/store.ts
```

The page draws this as a map: pick a part to see what it needs and what needs it. It reads imports in TypeScript, JavaScript, Rust and Python.

### Docs that name code which is gone

```text
$ untangle names
Gone: the code had it when the line was written
  AGENTS.md:1  sum_order
```

It checks the `code names` in your `README.md`, `AGENTS.md` and similar files. Git history tells a name that went away from one that was never yours, such as another tool's command.

## Keep the layers

Write down which way your code should depend, and let CI hold it there. `untangle layers --propose` prints a first draft of `untangle.txt` from how the code stands. With names and reasons added, it might read:

```text
# Top first. Code may use its own layer and any layer below it.
layer screens: src/screens
layer state: src/cart
layer rules: src/rules   # plain functions, no screens
layer parts: src/ui

# One link that is there today. The number may go down, never up.
allow src/ui -> src/cart 1   # until PriceTag takes a total

skip vendor/**
```

```bash
untangle layers --check
```

This fails when a file uses a layer above its own, or when it links to code that has no layer yet, such as a new folder. The reason after `#` is printed with the failure, so whoever broke the rule sees why it is there.

A folder stands for everything in it. When two lines fit a file, the longer path decides. Put a path with a space in `"quotes"`.

## How far to trust it

Every finding is a suggestion to read, not a fault. Independent AI readers judged samples from five codebases:

| List | Read | Clear | Could go either way | Wrong |
| --- | --- | --- | --- | --- |
| Repeated markup | 40 | 25 | 11 | 4 |
| Copied functions | 40 | 20 | 14 | 6 |
| Written by hand, though a component exists | 42 | 17 | 9 | 16 |

The last list is the weakest, because a clickable card or a custom control is often right as a plain `<button>`. [How this was measured](EVALUATION.md).

What it leaves out or can't see:

- Tests, generated files and minified `.js` files are not compared.
- Copies that are usually fine are listed apart and marked "often fine": one short expression, a drawing, versions of one file, and templates that each stand alone.
- Two functions that do the same job in different ways are not found.
- One changed line weighs a lot in a short function, and can push it below the default. `--alike 0.7` looks lower and finds more, with more noise.
- Vue and Svelte templates are not compared as components.
- For unused exports and dependencies, use [knip](https://knip.dev). For fixed rules on single imports, [dependency-cruiser](https://github.com/sverweij/dependency-cruiser) does more.

`untangle --help` lists every option. Add `--json` to any command but `report` for output a script can read.

## License

[MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), at your option.

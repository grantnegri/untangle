<div align="center">

# untangle

**Finds what your codebase wrote twice.**

It lists markup that was written again and functions that were copied and then drifted apart. This is hard to see from inside a codebase. Nobody opens two settings screens side by side to notice they are the same screen, and a fix made in one copy of a function says nothing about the other.

[Website](https://untangle.pennant.run) · [Example Report](https://untangle.pennant.run/example) · [Evaluation](EVALUATION.md) · [jit-doc-tree, Its Companion](https://github.com/grantnegri/jit-doc-tree)

[![CI](https://github.com/grantnegri/untangle/actions/workflows/ci.yml/badge.svg)](https://github.com/grantnegri/untangle/actions/workflows/ci.yml)
[![Rust 1.88+](https://img.shields.io/badge/rust-1.88%2B-0284c7?logo=rust)](Cargo.toml)
[![Zero Dependencies](https://img.shields.io/badge/dependencies-0-10b981)](Cargo.toml)
[![Agent Skill](https://img.shields.io/badge/agent%20skill-included-6366f1)](skills/untangle/SKILL.md)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-64748b)](#license)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/hero-dark.svg">
  <img src="assets/hero-light.svg" width="960" alt="Two copies of one function from an example shop. One skips removed items and the other still charges for them. The line that differs is highlighted in both.">
</picture>

<sub>Two functions in an example shop. The highlighted lines differ.</sub>

</div>

## Quick Setup

You need [Rust](https://rustup.rs) 1.88+, and Node to compare functions and add the skill. Neither command changes your code.

**1. Install the tool**

```bash
cargo install --git https://github.com/grantnegri/untangle
```

**2. Add the skill for your coding agent**

```bash
npx skills add grantnegri/untangle
```

**3. See what your codebase wrote twice**

```bash
untangle
```

This writes one HTML page and prints where it is. It changes nothing in your repository and runs none of its code.

## What It Finds

The examples below are parts of its real output on a small shop project.

### Markup Written Again

```text
$ untangle components
The same markup in several places
  6 elements × 2, the same structure  <section>
      src/screens/EmailSettings.tsx:4  EmailSettings (all of it)
      src/screens/SoundSettings.tsx:4  SoundSettings (all of it)
```

It reads TSX and JSX and compares tags, attributes, class names and nesting. The words on the screen don't count, so two screens match even when they say different things.

The same thing is often written again with other markup, so components that share a name are listed too, with what each one draws. They must also share about half of what they draw, or of their props. Private ones count, because a component that stays inside its file is often why there is a second.

```text
The same name for different components
  StatCard × 2
      src/screens/Billing.tsx:40  div>div*2
      src/screens/Dashboard.tsx:12  div>p*3
```

A shared name is a reason to look, not proof: two different things can both be called `Section`. Folders that share five or more names, such as a kit of components that was copied whole, take one line together.

`--by-hand` also lists plain elements, such as a `<button>`, where the project has a component for them. It is off by default because most of those are right as they are.

### Functions Written More Than Once

```text
$ untangle copies
  10 lines  orderTotal, cartTotal × 2, edited, at least 80% alike
      src/cart/store.ts:2
      src/rules/discount.ts:2
```

These are the two functions in the picture above. The page shows them side by side with the differing line marked.

This is a list of candidates. Functions can be built alike and have nothing to share, so your agent reads each one and reports only those it is sure of.

Files that hold several of the same functions are listed first, as a pair. That is often one file that was copied whole.

A copy is marked `nothing imports this file` when that is so and another copy would be left. Deleting it may then be a better fix than merging. The mark is about the whole file, not the one function, and it is a reason to check, not proof. Files that look like entry points, are named in settings, or may be loaded by a framework or a computed name are not marked. It covers TypeScript, JavaScript, Rust and Python. To find unused code in general, use [knip](https://knip.dev).

[jscpd](https://github.com/kucherenko/jscpd) compares the functions, in 15 languages. `untangle` runs a pinned version, groups its pairs into families, and sorts them by how many lines would go.

### The Same Job Done Twice With Different Code

Two functions can do the same job and look nothing alike. No rule here finds those, and `untangle` does not guess. It gives your agent the list to read instead:

```text
$ untangle inventory
src/cart/store.ts
  2-11  export orderTotal(items: Item[]): number  # What the customer pays.
```

`untangle inventory` lists every function and component at the top level of a file, with its signature, file, lines and doc comment, in TypeScript, JavaScript, Rust and Python. It says which ones other files can use. The rest are listed too, because a helper that stays private to its file is often written again in the next one. It gives no scores and no opinion on what belongs together. The skill has your agent go through the list one kind of job at a time, such as dates, paths or retries, open what may be the same, and look there before it writes a new helper. That part is the model's judgement, so two runs can differ.

Methods are not listed, nor are functions kept inside an object, a class or another function.

### The Component You Already Have

`--components` lists every component with what tells them apart: the props, how many files use each one, and what it draws.

```text
$ untangle inventory --components
src/ui/card.tsx
  2  export Card(title, children?)  4 files  section>h2  # A box with a heading.
```

`section>h2` is a heading inside a section, and `a>(b+c)` is an `a` around a `b` and a `c`. With `--json`, each component also has one real place that uses it. Your agent matches what you describe, such as "a small box that opens next to a button", against the code and that list. Give it the address of your running frontend, ideally a local dev server, and it also looks at the components it would merge on the screens where they appear. It only looks, and changes nothing there. Without an address it judges from the code and says so. `untangle` itself runs none of your code.

## With Your Agent

Ask for the list first:

> Use the untangle skill to show me what this codebase wrote twice. Start with the components, and don't edit anything yet.

The skill has your agent read every copy and ask one question: when one of these changes, must the others change for the same reason? If so, it merges them. If not, it leaves them alone and says why. It also reports a fix that one copy missed, and where nothing uses one side, it checks whether that side can simply go.

## Also: What Depends on What

Merging copies raises a second question: where should the one copy live, so that everything can reach it? `untangle layers` shows which parts of the code use which, and where two depend on each other both ways.

<div align="center">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/loop-dark.svg">
  <img src="assets/loop-light.svg" width="480" alt="The cart uses the rules, the rules use the UI parts, and one import in price-tag.tsx leads from the UI parts back to the cart. That last link is highlighted.">
</picture>
</div>

```text
$ untangle layers
  Loop of 3: cart, rules, ui
  Lightest side of each loop. That is a guess at which way was meant:
    ui -> cart in 1 file, against cart -> rules -> ui
      src/ui/price-tag.tsx:1 uses src/cart/store.ts
```

The page draws your code as a map: pick a part to see what it needs and what needs it. It reads imports in TypeScript, JavaScript, Rust and Python.

### Keep the Order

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

## How Far to Trust It

Every finding is a suggestion to read, not a fault. AI judges read what it finds in public repositories that it was not tuned on:

| What | Result |
| --- | --- |
| Components that could be one, found by an agent with the skill | 33 of 39, then 15 of 19 in other repositories |
| The ones that agent was sure of | 0 of 60 judged wrong, both times |
| Functions that do the same job, found by an agent with the skill | 32 of 37, then 9 of 12, in only 2 repositories each time |
| The ones that agent was sure of | 0 of 60 wrong, then 12 of 60, then 0 of 63 after the skill was corrected |
| `copies` by itself | 25 of 50 wrong, and 13 of 50 in other repositories |

So let an agent read the list from `copies` before you act on it. By itself it is wrong in a quarter to a half of cases. No person checked the judges, the counts are small, and looking at a running frontend is untested. [How this was measured](EVALUATION.md).

Plain elements where a component exists are only shown with `--by-hand`, because a clickable card or a custom control is often right as a plain `<button>`. In an earlier sample 16 of 42 were wrong.

What it leaves out or can't see:

- Tests, their helpers and fixtures, generated files and minified `.js` files are not compared.
- `copies` also leaves out files that a bundler wrote, and folders with a `LICENSE` or `COPYING` of their own, which usually hold somebody else's code. A folder with a manifest such as `package.json` stays in, and so does one whose license names the same holder as yours.
- Functions that are empty, return a fixed value or only pass their parameters on are not listed as copies.
- Copies that are usually fine are listed apart and marked "often fine": small functions with different names in five or more places (12 lines or fewer on average), one short expression, a drawing, constructors, a Rust trait method written once for each type, functions that differ only in their SQL, versions of one file, templates that each stand alone, and code in demo, example, starter and solution folders. Except for the kinds that go by folder or file name, copies that are the same word for word are never marked.
- Two functions that do the same job in different ways are not found by `copies`. The skill has your agent look for them in the inventory.
- One changed line weighs a lot in a short function, and can push it below the default. `--alike 0.7` looks lower and finds more, with more noise.
- A copy in a file that only another unused file imports is not marked. Nor is one in a file whose other functions are used.
- Components that do the same job with different names and different markup are not found by `components`. The skill has your agent look for them in the inventory.
- Vue and Svelte templates are not compared as components, and their outline is left empty.
- The count of files that use a component follows imports. A component that a framework loads by itself, such as a page, shows 0.

## Where to Read Next

| Task | Read First |
| --- | --- |
| List every option, or get output a script can read | `untangle --help`, and `--json` on any command but `report` |
| See the page it writes before you install it | [Example report](https://untangle.pennant.run/example) |
| Read how your agent decides what to merge | [The skill](skills/untangle/SKILL.md) |
| Check how the accuracy was measured | [Evaluation](EVALUATION.md) |
| Find unused exports, files and dependencies | [knip](https://knip.dev) |
| Set fixed rules on single imports | [dependency-cruiser](https://github.com/sverweij/dependency-cruiser) |
| Check which rules reach your coding agent, or find docs that name code which is gone (`untangle names` moved there) | [jit-doc-tree](https://github.com/grantnegri/jit-doc-tree) |
| See the project both tools come from | [The Pennant Run factory](https://factory.pennant.run) |

## License

[MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), at your option.

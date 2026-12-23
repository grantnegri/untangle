# Evaluation

How often a finding is right, how much an agent finds with the skill, and how well the tool reads code. Every reader and judge was an AI agent. No person checked their answers.

## On code it was not tuned on

Measured on 23 December 2026, on public repositories that played no part in setting the rules. An agent followed the skill, and two AI judges then read what it reported. The commits are versions of untangle.

**What an agent found**, out of the groups that two AI readers were both sure of:

| What | Version | Found | 95% range |
| --- | --- | --- | --- |
| Components that could be one, 10 repositories | `99f08a5` | 33 of 39 | 70–93% |
| Components that could be one, 10 others | `291ac90` | 15 of 19 | 57–91% |
| Functions that do the same job, from the inventory, 2 whole repositories | `99f08a5` | 32 of 37 | 72–94% |
| Functions that do the same job, from the inventory, 2 others | `291ac90` | 9 of 12 | 47–91% |

**What an agent was sure of and got wrong:**

| What | Version | Wrong | 95% range |
| --- | --- | --- | --- |
| Components that could be one, wrong by both judges | `99f08a5` | 0 of 60 | 0–6% |
| Components that could be one, wrong by both judges | `291ac90` | 0 of 60 | 0–6% |
| Functions that do the same job, 2 whole repositories | `99f08a5` | 0 of 60 | 0–6% |
| Functions that do the same job, 2 others | `291ac90` | 12 of 60 | 12–32% |
| Functions that do the same job, 4 more repositories | `d4cf177` | 0 of 63 | 0–6% |

Of the 12 wrong ones, 7 were helpers in test files, which the agent had searched by itself. The skill now says to leave those alone, and to drop thin wrappers, single expressions and ported code. The last row was measured with that text.

**`copies` by itself, with no agent reading the list:**

| Sample | Wrong by both judges | 95% range |
| --- | --- | --- |
| First, `99f08a5` | 25 of 50 | 37–63% |
| Second, `291ac90` | 13 of 50 | 16–40% |

A quarter to a half of what `copies` lists was wrong, depending on the repositories. **It is input for an agent, not a report.** The second sample is not an improvement over the first: they are different repositories, and that explains most of the difference. The rules changed again in `d4cf177`, so both samples are older than the current rules.

What to keep in mind:

- "Found" is measured against groups that two AI readers were both sure of. That leaves few groups, so the ranges are wide, and groups that both readers missed are not counted.
- The first two function runs covered only 2 repositories each, so they say little about other code.
- Most of the 33 groups of components came from one repository.
- The ranges treat each group as independent. Groups from one repository are not, so the real uncertainty is larger.
- Finding an existing component from a description worked in 38 of 40 cases. Ordinary search did as well, so the inventory is no better for that.
- Looking at a running frontend is untested.

## Earlier samples, on code it was tuned on

Measured on 22 December 2026, before the rules for small functions, empty bodies, tests and generated files were tightened. The projects were one private codebase (TypeScript, Python and Rust) and four public ones:

| Project | Commit |
| --- | --- |
| [dyad-sh/dyad](https://github.com/dyad-sh/dyad) | `272f14c4403d25b384286166b49fb746eb43be17` |
| [CherryHQ/cherry-studio](https://github.com/CherryHQ/cherry-studio) | `e8a8be55ee8e5f4f044165b3e18ce6a9f6498514` |
| [paperclipai/paperclip](https://github.com/paperclipai/paperclip) | `8ba2625b5625ced25672718e1457d12ed0f97611` |
| [getpaseo/paseo](https://github.com/getpaseo/paseo) | `1dd688c5cb67d3b7242528173b85dc0796e44de3` |

They were picked because they are large and have many components. They are not a random sample of all code.

Findings were drawn at random, about the same number from each project. Readers opened the code and judged each one. The readers had not seen the tool's rules or each other's answers.

A first sample of 113 findings was used to improve the rules. The figures below come from findings drawn later from the same projects, which no reader had seen. The figures for `copies` in this sample are left out, because the ones above replace them.

| List | Drawn | Clearly one thing | Could go either way | Wrong |
| --- | --- | --- | --- | --- |
| The same markup in several places | 40 | 25 | 11 | 4 |

| List | Drawn | The component fits as it is | It needs a small variant | The plain element is right |
| --- | --- | --- | --- | --- |
| Written by hand, though a component exists | 42 | 17 | 9 | 16 |

What this means in use:

- Repeated markup is mostly worth reading. More than half are clear cases.
- "Written by hand" is right about 6 times in 10. Most of the wrong ones are clickable cards, menu rows and small custom controls built on a plain `<button>`. A rule that leaves out buttons with laid-out content removed some of these, but the rate stayed the same.
- Of 20 findings drawn from those marked "often fine", 1 was a clear case: a three-line check written in 39 places.

With samples of this size, each share could be off by about 15 points either way. Projects also differ, so expect your own rate to differ.

The list of components that share a name came later and was not part of these samples. There are no figures for it here. Not part of them either were components of one or two elements, such as a status dot.

## How well it reads code

The scanner is small and has no parser library behind it, so it was compared with the real compilers.

| Check | Compared with | Result |
| --- | --- | --- |
| JSX trees | TypeScript's parser | 37,205 of 37,206 the same |
| Which file an import leads to | TypeScript's resolver, public projects | 88,573 the same, 9 different, 170 not found |
| Functions in the inventory | TypeScript's parser, dyad and paseo | all 27,050 found, with the same first and last line; 12,572 signatures of exported ones compared and the same |
| Python functions in the inventory | Python's `ast` module, a sample of its standard library and DeepTutor | all 8,460 found, with the same first and last line |
| Python imports | Python's `ast` module | 5,571 of 5,572 the same |
| Links between Rust crates | `Cargo.toml` | all 28 declared there |

Links between the modules inside a Rust crate had no compiler to compare with. An AI reader judged 50 of them, and 49 were right. It also listed by hand what 14 files use: 55 links, of which the tool had 52. The two causes, `super` in a `main.rs` and modules that arrive through `use super::*`, are fixed since.

The 9 are type files that sit beside a script of the same name. The 170 lead to vendored, generated or types-only files.

## Where the limits come from

- **0.8 alike:** the level jscpd, dupehound and fallow use for whole functions.
- **At least 3 elements, and 12 different tags, attributes, classes and nestings:** the author's choice. Below that, any two labels in a box match.
- **At least 6 classes, attributes and nestings for a component of one or two elements:** the author's choice. A status dot has that many, and a plain wrapper does not.
- **110 characters:** a `.js` file whose lines average more counts as minified, as in GitHub's [Linguist](https://github.com/github-linguist/linguist).
- **60 levels of nested markup:** twice a limit that already changed nothing in the five projects of the earlier samples. Without one, a broken file could take minutes or crash the tool.
- **10 lines for "one short expression":** the author's choice. The ones that readers turned down ran from 5 to 9 lines.
- **12 lines for "small, with different names":** the author's choice, after readers in a later test turned down many of these: small adapters, providers and constructors that follow one pattern. It holds for 5 places or more. Of 69 smaller groups read in the benchmark, 15 to 21 were real copies, so those are listed with the rest.

## Copies are not always bad

Studies of real projects found many copies worth keeping. In two large open-source systems, [as many as 71%](https://neverworkintheory.org/2011/08/16/cloning-considered-harmful-considered-harmful.html) of the copies examined could be judged good for upkeep. [Another study](https://arxiv.org/abs/1701.05472) of 1,427 groups found 724 whose copies differed, 203 of them by accident, and 107 of those were faults. That is why the skill asks whether copies must change together before it merges anything, and why drifted copies come with their differences marked.

No study we found shows that keeping layers in order reduces faults. The case for it is that a part in a loop cannot be understood or tested alone.

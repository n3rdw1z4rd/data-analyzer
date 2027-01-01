# mul.apin

A desktop app for investigating data in 3D: see how things are connected, find what isn't
obvious, and keep the evidence.

![The solar system in 3D: the Sun, planets with their moons, and belts of asteroids in the colors of their groups, above the node graph that links, arranges and colors them](images/solar-system.webp)

**New here?** [Getting started](getting-started.md) goes from installing it to a first look around.

## What it's for

Open a spreadsheet, a database, a network from another program or a folder of source code, and ask:

| Question | For example |
|---|---|
| **What belongs together?** | Which customers, reports or accounts form groups, and who connects them |
| **What doesn't fit?** | A link between two groups that otherwise have nothing to do with each other |
| **What do these have in common?** | Orders with the same address, sightings on the same day, events near each other |
| **What depends on what?** | Everything that a task, a file or a part would affect if it changed |
| **What changed?** | How a network grew, and what's different between two versions |

## How it works

- **Every row or file is a node**, a dot in space. Its columns are its details.
- **Links** show what belongs together. Some data comes with links. For the rest, the app makes them from what nodes have in
  common, such as the same city, or dates within a day.
- **Tools in a node graph decide what you see.** Each does one thing, such as filtering, coloring or finding groups, and
  wires pass nodes from one to the next. Take a tool out, and what it did is gone.
- **Your data stays as it is.** Data files you open are never changed, and everything happens on your own computer.

It's meant for up to about 100,000 nodes and 500,000 links. Tables can be larger, up to a million rows and more.

What the app finds are leads, not proof. Groups and odd links can be chance, and the app says how sure it is where it can.

## Find your way

| To | Read |
|---|---|
| Install it and look around | [Getting started](getting-started.md) |
| See which files it opens | [Open your data](open-your-data.md) |
| Filter, combine and color | [The node graph](node-graph.md), [Arrange and color](looks.md) |
| Connect rows without links | [Links](links.md) |
| Find groups, key nodes and odd ones out | [Find patterns](patterns.md) |
| Get to know a project's source code | [Look into a codebase](codebases.md) |
| Know what's in this version, and what isn't yet | [Release notes](release-notes.md) |
| See what comes next, such as 4D and quantum analytics | [Plan](plan.md) |

## The name

[MUL.APIN](https://en.wikipedia.org/wiki/MUL.APIN) is a Babylonian catalog of stars and constellations from
about 3,000 years ago: people looked at scattered points, and saw how they belong together. Where dots don't work, as in
commands, the app is called `mulapin`.

It's free software under the AGPL 3.0 license, with the [source on GitHub](https://github.com/n3rdw1z4rd/mulapin).

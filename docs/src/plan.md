# mul.apin: plan

Status: milestones 0, 1 and 2 are done. Moving through 100,000 nodes and 500,000 links
runs at 60 FPS on the reference machine, by drawing fewer links until it stops.

A desktop app for investigating large networks: load entities and their links,
see their structure in 3D, find what isn't obvious, and keep the evidence.

## What it must answer

| Question | Tools |
|---|---|
| How is this connected? | centrality, bridges, shortest paths, neighborhoods |
| What belongs together? | community detection, with a stability score |
| What doesn't fit? | links and nodes ranked against randomized networks |
| What depends on what? | dependency layers, cycles, impact of losing a node |
| What changed? | snapshot comparison, and communities that split, merge or drift |

**Every finding explains itself.** It records the method, its parameters, the
random seed, the data it ran on, and why each item was flagged. Running it again
on the same build and data gives the same answer.

## Decisions

| Area | Choice | Why |
|---|---|---|
| Platform | Desktop only | Native threads, files and memory |
| Language | Rust throughout | One language from data to GPU |
| App and UI | eframe / egui | Mostly panels, tables and filters around one 3D view |
| 3D | Our own wgpu renderer | A network is a few large buffers, not a scene of objects |
| Project file | SQLite | One file, safe writes, simple migrations |
| Import | CSV and TSV tables of links or of nodes with details, GraphML, GEXF and JSON networks, `Cargo.lock` and repositories. Later: Excel, JSON lists, SQLite, Parquet | Covers general data and the first dataset |

Left out until something needs them: DuckDB (see [Large tables](#large-tables)), GPU layout
(if the CPU layout misses its target), a web build, live data, multi-user work.

### Versions (checked 2026-12-24)

| Crate | Version | Note |
|---|---|---|
| eframe, egui, egui_extras | 0.38.1 | |
| egui-snarl | 0.14 | Tools and wires for the node graph; upgrade it with egui |
| wgpu | 30 | 31 is out, but eframe 0.38.1 requires 30; move them together |
| egui_tiles / egui_table / egui_plot | 0.19 / 0.12 / 0.39 | all target egui 0.38 |
| glam | 0.34 | vector maths |
| rusqlite | 0.44 | bundled SQLite |
| csv / parquet | 1.4 / 60.2 | |
| rayon | 1.12 | parallel loops |
| quick-xml / serde_json | 0.39 / 1.0 | GraphML and GEXF / JSON networks |

Each crate is added in the milestone that first uses it.

## Workspace

```
crates/da-core       graph store, attributes, snapshots, random numbers, generated networks
crates/da-io         importers, project file
crates/da-analysis   layout, structure, communities, anomalies, change
crates/da-quantum    quantum walk simulation, small QAOA experiments
crates/da-repo       repositories: Git, Mercurial, Subversion, CVS; imports
crates/da-render     wgpu: nodes, edges, picking, camera
apps/mulapin   egui app: panels, selection, jobs
```

`da-` is a placeholder prefix.

**Rules**

1. Only `da-render` and the app may depend on wgpu or egui. Everything else builds
   and tests without a GPU. CI checks this.
2. Randomness comes from one seeded generator, with a named stream per purpose.
3. No iterating over a `HashMap` where the order can reach a result.
4. Imported files are untrusted: check sizes and ranges, and report bad rows.
5. Non-obvious Rust gets a short `// Rust:` comment.

## Data model

- **Nodes** have a stable text key from the source and a dense `u32` index used
  everywhere else.
- **Links** are directed, with a kind and a weight. They are stored as compressed
  adjacency (CSR) in both directions, so "depends on" and "used by" are both fast.
  Methods that need undirected input use a derived view and say so.
- **Attributes** are typed columns (number, category, text, time).
- **Snapshots** share one set of node indices across all time. Each node, link and detail
  has the stretch of snapshots it lasted, so a node keeps its identity and place.
- **Positions** are four numbers per node from the start, so a 4D layout needs no
  new format.

## Background jobs

Analysis never runs on the UI thread. A job gets an immutable, shared copy of the
graph, reports progress, checks a cancel flag inside its loops, and returns a
result. Results from an outdated graph are marked stale, never shown as current.

## Rendering

- The 3D view draws to its own texture with its own depth buffer, and egui shows
  that texture. It redraws only when something changes.
- Nodes are instanced quads shaded as spheres. Links are instanced thin quads.
- Picking draws node ids to an offscreen texture and reads back the area around
  the cursor, so its cost doesn't grow with the number of nodes on the CPU.
- Labels are egui text, for the selection and the most important visible nodes.
- Color is never the only signal: selection and flags also change size or outline.

**Main risk:** 500,000 overlapping transparent links. Triangle count should be
fine; repeatedly shading the same pixels may not be. It would also look like a
hairball. Fallbacks: show only the strongest links, bundle links between
communities, or draw links at lower resolution.

**First result** (Apple M5, 100,000 nodes, 500,000 links, 2020 x 1540 pixels):

| Scene | FPS |
|---|---:|
| All links, whole network | 19 |
| All links, close up | 10 |
| All links, close up, not smooth | 23 |
| Strongest 25%, close up | 115 |
| Strongest 10%, close up | 190 |
| No links, close up | 258 |

Nodes are cheap and links are the whole cost. **Fallback chosen:** while the view
moves, draw an even sample of the links, as many as keep 60 FPS, made less
see-through so the picture looks the same. When it stops, draw them all once.

**With the fallback** (same machine and network, 1960 x 1540 pixels):

| Scene | FPS | Slowest frame | Links drawn |
|---|---:|---:|---:|
| Whole network | 60 | 17.4 ms | 134,129 |
| Close up | 60 | 17.7 ms | 79,045 |

## Analytics

| Area | First version | Checked against |
|---|---|---|
| Layout | Force-directed with a Barnes–Hut octree, on the CPU | known shapes (grid, ring, tree) |
| Centrality | degree, PageRank, sampled betweenness | NetworkX |
| Structure | components, bridges, shortest paths | NetworkX |
| Communities | Leiden; stability from repeated seeded runs | planted communities, igraph |
| Hierarchy | cycles collapsed (SCC), then dependency layers, everything each node needs | hand-made cases, following every link, NetworkX |
| Anomalies | see below | planted anomalies |
| Change | added / removed, community matching by overlap | planted changes |

NetworkX and igraph only produce expected results for tests. The app never needs
Python.

**Anomalies.** Compare with chance, keeping how much each group links to others. A link is
odd if there are far fewer between its two groups than chance would give. A node is odd if
far more of its links leave its group than is usual there. The chances are worked out
directly (Poisson and binomial) rather than from many random networks, which would take
long and be less exact. Testing thousands of links always turns up some "rare" ones by
luck, so results are corrected for that (false discovery rate, 5%). An anomaly is a lead to
check, not a verdict, and the UI says so.

Measured on 10 generated networks per line, with 20 groups in a ring that link only to
their neighbors, 20 planted links between far groups, and 10 nodes that link to anyone.
Precision is how much of what it found was planted; recall is how much of what was planted
it found.

| Nodes | Links per node | Groups | Links: precision | Links: recall | Nodes: precision | Nodes: recall |
|---:|---:|---|---:|---:|---:|---:|
| 1,000 | 3 | known | none found | 0% | 100% | 97% |
| 1,000 | 3 | found by the app | 94% | 16% | 100% | 93% |
| 1,000 | 10 | known | 100% | 33% | 100% | 100% |
| 1,000 | 10 | found by the app | 100% | 27% | 100% | 99% |
| 4,000 | 5 | known | 100% | 94% | 99% | 100% |
| 4,000 | 5 | found by the app | 89% | 64% | 100% | 95% |

So what it reports is nearly always right, but it misses odd links in small networks, where
there are too few links to tell. In 40 networks where only chance decides, it reported
something in one. Planted nodes have four times as many links as others; ones with few
links are harder to find.

## 4D

Two different things, kept apart in the UI:

1. **Time** (main use). A scrubber over snapshots, side-by-side comparison, and
   movement blended between them. Blended frames are labeled as in-between, since
   they aren't data.
2. **A fourth spatial axis** (extra lens). Lay the network out in 4D and rotate it
   through the 3D view. It can separate groups that overlap in 3D. Distances on
   screen are still a projection, so findings never rest on this view alone.

## Quantum

Everything here is simulated on ordinary hardware. **It gives no speedup**, and the
UI says so. The question is whether it shows something ordinary methods miss.

- **Quantum walks:** a walk that spreads with interference, so it can linger or
  skip where a random walk just diffuses. Computed with a Chebyshev expansion over
  the sparse network. A quantum walk never settles, so results are averages over
  time.
- **QAOA:** splitting a small selection in two, up to 20 nodes (one qubit each,
  16 MiB of state). An experiment, not a tool for the full network.
- **Always side by side:** each result appears next to its ordinary counterpart
  (random walk, or the exact best split), with the difference shown.
- **Checks:** total probability stays 1; small networks match exact solutions.
- **Exit rule:** if it finds nothing extra on planted data, it stays labeled
  experimental and never feeds the anomaly ranking.

## VR and AR

Walk around a network, or hold it in your hands: grab, turn and scale it with two
controllers, point at a node to select it, scrub time with a thumbstick. In AR the
network sits in the room; in VR it surrounds you.

- **OpenXR** is the standard interface for headsets and controllers, and works from
  Rust. It covers most PC headsets and Meta Quest.
- **A Mac can't be the first target.** macOS has no headset runtime from a major
  vendor. PC headsets need Windows or Linux, a Quest on its own needs an Android
  build, and Apple Vision Pro uses Apple's own interface instead of OpenXR.
- **It's demanding.** Two eyes at 72 to 120 frames a second, where a late frame can
  make people unwell. The automatic link count is a start, but it needs a higher
  target and must never draw a slow full picture mid-session.
- **egui doesn't draw in 3D space.** Panels would be drawn to a texture and placed
  in the scene.

What this asks of earlier work: the renderer stays separate from the window, takes
any eye position, and can draw into textures it's handed. Input goes through named
actions (orbit, select, zoom) rather than mouse events, so controllers can trigger
the same ones.

## First datasets

1. **Rust dependencies.** Read `Cargo.lock` through a repository's git history: a
   real network, hierarchical, changing over time, with no private data.
   - A node is a package name plus its compatible version line (`serde 1`), with
     the exact version as an attribute. Otherwise every patch update would look
     like one package leaving and another arriving.
   - `Cargo.lock` doesn't separate normal, build and dev dependencies. The UI
     mustn't imply that it does.
2. **Generated networks** with planted communities, anomalies and changes, at any
   size. These have known answers, so they measure whether the analytics work.

## Before milestone 3: connections of your own

Real data often has no links. Finding them comes before analyzing them.

1. **Done:** the camera orbits and zooms around the selection.
2. **Done:** any table can be opened, with its columns recognized and coordinates put on
   a globe.
3. **Done:** any column can decide x, y, z or time, with a time slider.
4. **Done:** check a node's details to connect it to every node that shares them.
5. **Done:** what's checked can become links between all nodes, with a count first and a
   limit.

## Before milestone 6: codebases and the node graph

1. **Done:** a repository opens with its files as nodes, in folders, linked by imports or
   by changing together, over its whole history. Git, Mercurial, Subversion and CVS.
   Measured on 2026-12-25:
   - Django: 9,116 of the 9,117 imports that a separate check with Python's own parser
     finds. It also found 15 others. Most are scripts importing their neighbors, which
     that check doesn't look for; at least one is only an example in a comment.
   - ripgrep and Redis: every count of commits and shared commits matched a separate one,
     for files that were never renamed.
   - ripgrep's crates: links for all 17 dependencies between them that Cargo reports, measured
     on 2026-12-26. None were found between crates that don't depend on each other.
   - TypeScript: all 16,060 imports that TypeScript's own compiler finds within six projects,
     among them Vue, tRPC, Excalidraw and Angular's components. Measured on 2026-12-26.
   - 18 seconds for Django, with 7,109 files and 34,535 commits; 1 for ripgrep.
   - Mercurial, Subversion and CVS are tested only on small repositories made for that.
2. **Done:** other network formats: GraphML, GEXF, and six forms of JSON. Files that NetworkX and
   igraph wrote, with 400 nodes and about 1,500 links, came back with every node, link,
   strength and detail. Files with 100,000 nodes and 500,000 links take under a second to read on
   the build machine. Details of links have no place yet, except for strength.
3. Nested JSON, and other tables, which are part of milestone 6.
   - Nested JSON as containers: objects and arrays that hold others, like folders hold files.
     They get the same circles, card, links, pins and filters, so what's made for folders has to
     become general first.
4. **Done:** menus. The left panel had grown too long, so it shows one tool at a time, and
   every command is in one list that menus and shortcuts share. A menu bar drawn by macOS
   can use the same list once there's a packaged app.
5. A node graph for filtering: tools that each pass on some of the nodes, to fade or hide
   the rest, or to color them.
   - **Done:** the tools. One filter that searches names and then follows links takes 15 ms
     for 100,000 nodes and 500,000 links, on the build machine, before drawing.
   - **Done:** choosing a folder, a community, a circle or what a node needs is one of those
     tools, so there's one filter instead of two.
   - Nearly everything about the data moves in there: analyses, colors and arranging become tools, so an
     analysis works on whatever is wired into it, and a project keeps how it got its results.
     - **Done:** the layout for it. Tabs at the bottom, a card with a line to the selected node, a
       legend that chooses the colors, and names only for nodes that can be seen.
     - **Done:** the legend and the timeline are in the **Appearance** and **4th Axis** tools.
     - **Done:** files and folders are in the **Folder** tool, and the Work Panel with the node graph goes at any
       side of the window.
     - **Done:** the Network tab is gone. What's open is in the **Data** tool, where everything begins.
       A right-click puts a tool into a wire or after another.
     - **Done:** every link comes from a tool, and a node's card says which tool made each.
     - **Done:** an **Appearance** tool gives the nodes that come in a color and size, and a **Filter** can keep what's
       selected or pinned.
     - **Done:** a **Table** tool lists every column, and turns text into x and y, colors, times and more.
     - Next: the same for **Layout**, so that one group can go by links and another along axes, in one view.
     - Then comes [the first release](#the-first-release-010).
     - **Done:** folders are containers: nodes that hold others, which can be selected, pinned and
       filtered by.
     - **Done:** tools for arranging, axes and time, and looks, instead of the bar and a menu.
     - **Done:** tools for the analyses, which work on what's wired into them.
     - **Done:** the panel on the left has only files and folders. Settings, samples and help are small
       windows, and everything that can be hidden has the same × in its corner.
     - **Done:** several nodes can be selected together, in the 3D view and the table.
   - Plugins: tools that people write themselves, after the built-in ones, so that both use the
     same interface. A plugin takes in nodes and passes on nodes, or new details for them. Lua
     first: it's small, comes with the app, and can be kept from files and the network, which
     matters when a project comes from somebody else. Perhaps Python later, for NumPy and
     pandas, using whatever is installed.
6. **Done:** searching inside files, like `grep`, as a tool. The lines found are listed beside the graph.
   Measured on 2026-12-27, on the build machine:
   - Eight searches in ripgrep and in Django found the same lines in the same files as `git grep`. The only
     exceptions were in four images, fonts and compressed files, which the app leaves out by their endings.
   - Reading Django's 7,109 files takes 1.5 seconds, once. Each search after that takes under 0.1.
   - Later, perhaps: searching past versions, to see when something first appeared.
7. Later: reports on whatever is selected or passes the node graph, for any kind of data.
8. Perhaps: Perforce and SourceSafe, whose repositories need their own programs to read.

## The first release, 0.1.0

No new features before it, only fixes. The app is called **mul.apin** now, and what's left is:

1. Make the packages for all three systems, and try each one.
2. Write down what's in it, and what isn't yet.
3. The version number, the tag and the release itself, which the maintainer does by hand.

The repository and the address of the docs still have the old name, data-analyzer. Changing that is a separate choice.

Right after it: several **Layout** tools, where each places only the nodes that reach it.

## Before milestone 6: codebases and the node graph

1. **Done:** a repository opens with its files as nodes, in folders, linked by imports or
   by changing together, over its whole history. Git, Mercurial, Subversion and CVS.
   Measured on 2026-12-25:
   - Django: 9,116 of the 9,117 imports that a separate check with Python's own parser
     finds. It also found 15 others. Most are scripts importing their neighbors, which
     that check doesn't look for; at least one is only an example in a comment.
   - ripgrep and Redis: every count of commits and shared commits matched a separate one,
     for files that were never renamed.
   - ripgrep's crates: links for all 17 dependencies between them that Cargo reports, measured
     on 2026-12-26. None were found between crates that don't depend on each other.
   - TypeScript: all 16,060 imports that TypeScript's own compiler finds within six projects,
     among them Vue, tRPC, Excalidraw and Angular's components. Measured on 2026-12-26.
   - 18 seconds for Django, with 7,109 files and 34,535 commits; 1 for ripgrep.
   - Mercurial, Subversion and CVS are tested only on small repositories made for that.
2. **Done:** other network formats: GraphML, GEXF, and six forms of JSON. Files that NetworkX and
   igraph wrote, with 400 nodes and about 1,500 links, came back with every node, link,
   strength and detail. Files with 100,000 nodes and 500,000 links take under a second to read on
   the build machine. Details of links have no place yet, except for strength.
3. Nested JSON, and other tables, which are part of milestone 6.
   - Nested JSON as containers: objects and arrays that hold others, like folders hold files.
     They get the same circles, card, links, pins and filters, so what's made for folders has to
     become general first.
4. **Done:** menus. The left panel had grown too long, so it shows one tool at a time, and
   every command is in one list that menus and shortcuts share. A menu bar drawn by macOS
   can use the same list once there's a packaged app.
5. A node graph for filtering: tools that each pass on some of the nodes, to fade or hide
   the rest, or to color them.
   - **Done:** the tools. One filter that searches names and then follows links takes 15 ms
     for 100,000 nodes and 500,000 links, on the build machine, before drawing.
   - **Done:** choosing a folder, a community, a circle or what a node needs is one of those
     tools, so there's one filter instead of two.
   - Nearly everything about the data moves in there: analyses, colors and arranging become tools, so an
     analysis works on whatever is wired into it, and a project keeps how it got its results.
     - **Done:** the layout for it. Tabs at the bottom, a card with a line to the selected node, a
       legend that chooses the colors, and names only for nodes that can be seen.
     - **Done:** the legend and the timeline are in the **Appearance** and **4th Axis** tools.
     - **Done:** files and folders are in the **Folder** tool, and the Work Panel with the node graph goes at any
       side of the window.
     - **Done:** the Network tab is gone. What's open is in the **Data** tool, where everything begins.
       A right-click puts a tool into a wire or after another.
     - **Done:** every link comes from a tool, and a node's card says which tool made each.
     - **Done:** an **Appearance** tool gives the nodes that come in a color and size, and a **Filter** can keep what's
       selected or pinned.
     - **Done:** a **Table** tool lists every column, and turns text into x and y, colors, times and more.
     - Next: the same for **Layout**, so that one group can go by links and another along axes, in one view.
     - Then comes [the first release](#the-first-release-010).
     - **Done:** folders are containers: nodes that hold others, which can be selected, pinned and
       filtered by.
     - **Done:** tools for arranging, axes and time, and looks, instead of the bar and a menu.
     - **Done:** tools for the analyses, which work on what's wired into them.
     - **Done:** the panel on the left has only files and folders. Settings, samples and help are small
       windows, and everything that can be hidden has the same × in its corner.
     - **Done:** several nodes can be selected together, in the 3D view and the table.
   - Plugins: tools that people write themselves, after the built-in ones, so that both use the
     same interface. A plugin takes in nodes and passes on nodes, or new details for them. Lua
     first: it's small, comes with the app, and can be kept from files and the network, which
     matters when a project comes from somebody else. Perhaps Python later, for NumPy and
     pandas, using whatever is installed.
6. **Done:** searching inside files, like `grep`, as a tool. The lines found are listed beside the graph.
   Measured on 2026-12-27, on the build machine:
   - Eight searches in ripgrep and in Django found the same lines in the same files as `git grep`. The only
     exceptions were in four images, fonts and compressed files, which the app leaves out by their endings.
   - Reading Django's 7,109 files takes 1.5 seconds, once. Each search after that takes under 0.1.
   - Later, perhaps: searching past versions, to see when something first appeared.
7. Later: reports on whatever is selected or passes the node graph, for any kind of data.
8. Perhaps: Perforce and SourceSafe, whose repositories need their own programs to read.

## The first release, 0.1.0

What's left before it, after several **Layout** tools:

1. Check whether others use the name **Steve**, or else **Mulapin**: apps, packages, websites and trademarks.
2. Give the app that name everywhere: the window, menus, icons, packages, docs, and the folder with its settings. What was saved under the
   old name still has to open. The repository's own name is a separate choice, since it changes the addresses of the docs.
3. Make the packages for all three systems, and try each one.
4. Write down what's in it, and what isn't yet.
5. The version number, the tag and the release itself, which the maintainer does by hand.

## Before milestone 6: the node graph in charge

If you see it, a tool put it there. Until now the graph has mostly been a filter over a network that
was there already. Instead, nodes, links and details travel along the wires, and the 3D view, the
cards and the table show what reaches **Result**.

1. **Done:** large tables, since those are what will travel. See below.
2. **Done:** the data gives only its rows. Every link comes from a tool, several of which can work
   side by side, and a node's card says which tool made a link. Analyses and filters still see all links, not only those made
   before them in the graph.
3. **Done:** the table shows the name first, then the data's own columns, then what tools worked out, marked with
   the tool. A dot in each row has the color that the graph gives its node.
4. **Done:** a folder opens as it is on the disk. **Git** or another history, and languages such as **Rust** and
   **TypeScript**, are tools of their own: a history adds who changed what and when, and a language adds
   imports. Plugins should be able to add such tools too. That needs an interface, which comes with
   plugins.
5. **Done:** new sample data to open with instead of the random network: rows of numbers and text without
   links, with 42 as the default seed. The solar system is under **File > Examples**. A tool makes its links
   from the `orbits` column.
   - **Done:** tools that read numbers and times out of text, like x and y from `Point(12.5, -3)`.
6. **Several sources in one graph**, after 0.1.0. **Data** becomes **Data Source**, and there can be any
   number of them.
   - Each says what type it is: file, folder, API, stream or network.
   - Files and folders come first, since the app can read those already. Then a whole database, with a source for each
     table and links from its foreign keys, and then web APIs. Streams come with
     [milestone 7](#milestone-7-live-data).
   - Each source has its own columns, and every node says which source it's from, to filter and color by.
   - The tools that make links can go from one source to another, such as from orders in a file to customers in
     a database.
   - Two sources of the same kind can be compared, as two versions can now.
   - A project keeps all of them, and a node graph saved by itself says which sources it needs.

### Large tables

Tried on 2026-12-27 with 1,400,000 made-up asteroids of 14 columns, 173 MB as CSV, on the build
machine with four cores:

| | Before | Now | DuckDB 1.20001.0 |
|---|---|---|---|
| Open the file | 7.3 s | 2.2 s | 1.5 s |
| Memory afterward | 985 MB | 324 MB | 294 MB |
| Keep one of nine classes | 55 ms | 2 ms | not measured alone |
| Search the names | 63 ms | 68 ms | 19 ms |

Every different text is kept once now, and rows have its number. That comes close enough to DuckDB
to do without it: building it took 17 minutes, and a program with little else in it is 56 MB. It's
still the candidate for SQL, and for data that doesn't fit in memory.

## Milestone 6: for data analysts

After the node graph, because most of this is tools in it too.

1. **Everyday formats:** Excel and SQLite are **done**. Next are JSON lists, Parquet and Arrow.
2. **Statistics packages:** data files from SAS, SPSS and Stata, with the labels they give to
   values. Not running SAS programs: that would mean rebuilding a language.
3. **Preparing data:** join tables, group, total, pivot, and fix types and gaps. Each is a tool, so a
   project keeps every step from the file to the picture.
4. **Queries:** a tool with SQL for whatever is wired into it. DuckDB is a candidate, if the size it
   adds is worth it.
5. **Statistics and charts:** summaries, distributions, correlations and regression, checked
   against references, in a tab that follows the 3D view and the other way around.
6. **Scripts:** the same as plugins.

## Milestone 7: live data

1. Follow a file as it grows, or what another program pipes in.
2. Then WebSockets, Kafka and MQTT.

New nodes have to appear without moving the others much, old ones have to leave so that memory
doesn't run out, and analyses have to keep up without starting over. The 4th Axis tool can hold a
stream still and go back in it.

## Milestones

Each ends in something usable. Timing and visual checks need a local run on the
reference machine, an Apple M5 laptop.

| # | Delivers | Done when |
|---|---|---|
| 0 | Workspace, CI, seeded random numbers, generated networks | Checks pass on Linux |
| 1 | Render test: 100,000 nodes and 500,000 links, orbit, picking | 60 FPS while orbiting on the M5, or a fallback is chosen |
| 2 | Import, layout, search, table, selection, project file | A real `Cargo.lock` can be opened, explored, saved and reopened |
| 3 | Structure, communities, hierarchy | **Done:** results match the references and planted communities |
| 4 | Anomalies, with reasons, pins and notes | **Done:** precision and recall on planted data are measured and written down |
| 5 | Time: snapshots, scrubber, comparison | **Done.** A repository's dependency history can be replayed and compared |
| 6 | For data analysts: formats, preparing data, SQL, statistics, charts, scripts | A table can go from file to chart without leaving the app, and statistics match references |
| 7 | Live data | A stream runs for an hour with steady memory and a calm picture |
| 8 | 4D spatial lens | Rotates at the milestone 1 frame rate |
| 9 | Quantum lens | Side-by-side comparison works; the exit rule has been applied |
| 10 | Packaged Mac app | Installs and opens on a clean Mac |
| 11 | VR and AR with controllers | Comfortable at the headset's own frame rate |

100,000 nodes, 500,000 links and 60 FPS are targets, not measurements.

## Open questions

- Is Rust dependency data the right first dataset?
- Which headset comes first? It decides the platform for VR and AR.
- Which systems to test and package for? CI covers Linux on every push, and
  macOS and Windows on request. Milestone 10 packages for the Mac.
- Final name and crate prefix.

# Getting started

## Run it

Install Rust with [rustup](https://rustup.rs), clone the repository, then:

```bash
cargo run --release -p mulapin -- Cargo.lock
```

That opens the network of packages this app is built from. Without a file, it makes up
[sample data](#sample-data). The first build takes a few minutes. The right version of Rust installs itself.

A Linux build, and sometimes macOS and Windows ones, is also attached to each run of the
[CI workflow](https://github.com/n3rdw1z4rd/mulapin/actions/workflows/ci.yml).
Downloading it needs a GitHub account.

To install it like any other app, with its own icon, see [Packages](packages.md).

## Find your way around

- **The menus** hold every command. Point at a gray one to see why it can't be used now.
- **The Inspector** is about the selected [nodes](#select-several-nodes) or folder, with a line to each. Drag it wherever it's out of the way.
  **More** shows everything there is to know.
- **Help > About** has links to the source code and this guide.
- **The cube** at the lower left of the 3D view turns along with it. Click a side to look from there, or
  one of its flat corners for a view at an angle. Drag it to orbit.
- **The Work Panel** has three tabs. **Pins** lists [what you pinned](#pin-what-you-find), with your notes. **Table** lists the nodes; point at a column's name to see what kind of
  detail it is, and how many are different or missing. **Node Graph** begins with what's open, in the
  **Data** tool, and decides how everything is [arranged](#layout-and-timeline), [looks](#color-and-size) and is [filtered](#filter-with-the-node-graph), and has
  the [tools](#find-patterns) that find things.
  Its **Timeline** tool plays [versions](#go-through-a-networks-history) and
  [time](#move-through-time). **Larger** fills the window with the panel.
- **The line at the bottom** says what's going on, what's hidden, and which version or moment you're
  looking at. Click that to go to the **Timeline** tool.

The four small buttons next to the Work Panel's **×** put it at the left, the top, the bottom or the right of the
window. Beside the 3D view, there's room for both. The app remembers the side for next time. Drag the panel's
edge to give it any size, from nothing to the whole window, or double-click the edge to put it in the middle of the window. `Cmd+B` (Mac)
or `Ctrl+B` closes the panel and brings it back.

Names appear on nodes that nothing covers, as far as there's room. Zoom in to see more. They settle
when the view stops moving. Click a name to select its node, or a folder's name to select the
folder.

The small **×** in the corner of a panel or the Inspector closes it. The **View** menu brings it
back, and hides names too. The Inspector also comes back when you select something.

**File > Settings…**, or `Cmd+,` (Mac) and `Ctrl+,`, has how things are drawn, and measures how fast.

## Open your own data

Choose **File > Open…**, drop a file on the window, or give its name on the command line.

| File | What it becomes |
|---|---|
| `Cargo.lock` | A Rust project's packages. A link means "depends on". |
| A folder | Any folder, with or without version control. Its files become nodes. See [Look into a codebase](#look-into-a-codebase). |
| `.graphml`, `.gexf`, `.json` | A network from another program. See [Networks from other programs](#networks-from-other-programs). |
| `.csv`, `.tsv` | A table where each row is a link, or a node |
| `.xlsx`, `.xlsm`, `.xlsb`, `.xls`, `.ods` | A sheet from Excel or LibreOffice. See [Workbooks and databases](#workbooks-and-databases). |
| `.db`, `.db3`, `.sqlite`, `.sqlite3` | A table from an SQLite database |
| `.network` | A project you saved |

### Networks from other programs

| File | Written by |
|---|---|
| `.graphml` | NetworkX, igraph, Gephi, yEd |
| `.gexf` | Gephi, NetworkX |
| `.json` | D3, NetworkX, Cytoscape, vis.js, Sigma and the JSON Graph Format |

- **Names** are the nodes' labels. Where several nodes have the same one, their ids follow it.
- **Details** of nodes become columns. Those of links aren't read yet, apart from their strength
  (`weight`, `strength` or `value`), and the app tells you which were left out.
- **Links without a direction** stay that way. **Dependencies** can't make layers of them. A JSON
  file that doesn't say is read as going from source to target.
- **Places** aren't used, because the app lays networks out itself in 3D. From Gephi and Cytoscape they're
  kept as columns, so the [**Layout**](#choose-what-decides-positions) tool can put nodes back where they were.
- In a GEXF file that changes over time, only the last value of each detail is read.

### Tables of links

The first row names the columns. `source` and `target` (or `from` and
`to`) hold the names of the two nodes. A table with just two columns is read this way
whatever they're called. A `weight` or `strength` column is optional:

```csv
source,target,weight
ann,bo,3
bo,cy,1.5
```

Rows that make no sense are left out. Click **to check** in the line at the bottom to see which.

The tool **Links from File** in the [node graph](#filter-with-the-node-graph) shows them. Take it out,
and only the nodes are left.

The nodes are then laid out: linked nodes pull together, the rest push apart. You can
look around meanwhile, or stop it early. The same file always gets the same layout.

### Tables of anything else

Any other table gets one node per row, with every column as a detail. The app works out
what each column holds. Point at its name in the **Table** tab to see that:

- **Number**: amounts. Codes with leading zeros, like the postcode 02134, stay text.
- **Date**: `2020-03-04`, `3/4/2020 5:30 PM`, `4.3.2020` and similar, with a four-digit
  year. If day and month could be either way around in the whole column, it's read as
  month first, and the app says so.
- **Place**: columns called latitude and longitude (or lat, lon, lng). Longitude can go from -180 to 180 or from 0 to 360.
- **Category**: words that repeat, like countries. Good for colors.
- **Text**: everything else.

Empty cells, `NA`, `N/A`, `NULL` and `NaN` count as missing. A value that doesn't fit the
rest of its column becomes missing too, and is listed there.

With coordinates, nodes go on a globe, and those without any are hidden and counted.
Without coordinates they're scattered at random, so their places mean nothing yet.

If the app guesses wrong about links or nodes, change **Each row is** in the **Data** tool.

### Workbooks and databases

These can hold several tables, and the app opens one at a time: the one with most rows, not counting
those with only one or two columns. Choose another under **This sheet** or **This table** in the
**Data** tool. From there on it's a table like any other.

In a workbook:

- **Titles above the headings** are left out, and so are empty rows and columns.
- **Formulas** give the result that was saved with them. Errors like `#DIV/0!` count as missing.
- **Times without a date** and durations are text, like `26:03:00`.
- **Hidden sheets** aren't opened by themselves, but you can choose them.
- Workbooks with a password can't be read. From Numbers, export to Excel first.

In a database:

- **Views** can be chosen too.
- **Binary values**, such as pictures, are left out and counted.
- **A table that connects two others**, like songs and playlists, gets a node per row. As links, song 1
  and playlist 1 would become the same node.
- The file is never changed.

Rows are numbered from the first one below the headings.

**Save** keeps the network, its layout and your view in one `.network` file. That's a
SQLite database, so other tools can read it too.

**Unsaved changes** at the bottom, and a dot in the window's title, remind you when there's
something to save: colors, arrangement, filters, analyses, links you made, pins and so on.
Looking around, selecting, searching and playing don't count.

### The last session

The app opens the way you closed it, whether you saved or not. So closing never asks anything.

- **Opening something else** in the app replaces the session. If it isn't saved, the app asks first.
- **Starting the app with a file**, from the command line, sets an unsaved session aside. Get it back
  from **File > Unsaved Sessions**. It stays there until you save it, or open it and then choose
  **Don't save**.
- **If a project file is newer** than the session, and you had nothing unsaved, the app opens the file.
- **A crash or a power cut** can still lose changes since the last start: the session is written when the app closes.

For the sample data instead of the last session, start with `--rows 2000`.

## Look into a codebase

Choose **File > Open Folder…**, drop a folder on the window, or name one on the command line. Every
file becomes a node, just as it is on your disk. Tools add the rest:

- **A tool for each language**, such as **Rust** or **TypeScript**, links its files to those they import, include, copy or
  call. They're there from the start. With over four languages, a single **Imports** tool does it for all of them.
- **Git**, **Mercurial**, **Subversion** or **CVS** adds the history: who changed what, and when. Choose it under
  **Add**. Then only files that Git keeps are shown, so what was built or
  ignored is gone. Delete the tool or its wire to see the folder as it is again.
- **Changed Together**, under **Add**, joins files that the same commits keep changing, stronger the more often. It
  needs a history. Commits with over 30 files are left out, since they say nothing about which belong together.

Adding or removing a history reads the folder again, which can take a while for a large one. Your tools, pins
and colors stay. What analyses found goes, since it was about other files.

**Add** lists only the system and the languages that the folder has. If you open a folder inside a repository, its
history is only about that folder. Hidden folders and those like `node_modules` and `target` are left out, except for files that
the history has.

| History | What's needed |
|---|---|
| Git, Mercurial, Subversion | A clone or working copy, and the program itself (`git`, `hg`, `svn`) |
| Subversion on a server | A working copy. Imports are only known for the latest version. |
| CVS, RCS | The repository's own folder, with the files that end in `,v`. No program is needed. |

If there's only the history and no files, as on a server, the tool is there from the start.

Nothing in a repository is run or changed.

- **Folders** are circles, one inside the other. In the **Folder** tool of the node graph, click
  a folder to show only what's in it, and again to show everything. To bring this arrangement back after
  another one, choose **by folder** in the **Layout** tool.
- **A folder is a node too.** Click its name in the 3D view to select it. The view turns around it, and the links
  that lead out of it stand out. The Inspector counts those links. **More** lists the folders and
  files they go to, and its commits. **Only this** fades everything outside it. **What it needs** and
  **What needs it** follow the links of all its files. You can pin a folder and write a note, too.
- **Hidden pairs**, in the **Folder** tool once there's a history, change together although neither imports the other. Click one to see
  the commits that changed both. It can be chance, so read those before you conclude
  anything.
- **The Inspector** lists for a file, under **More**, what it imports, what imports it, and its commits.
- **Open**, in the Inspector while files are arranged **by folder**, opens the file as it is on your disk now, in the app your
  system has for it. That's the same as a double-click in Finder or Explorer, so scripts may run.
- **Play**, in the **Timeline** tool, which comes with a history, replays it by day, week, month or longer,
  depending on how long it is. A file that was renamed stays the same node.

#### What's known about a file

| | Details |
|---|---|
| Any file | area, folder, type, lines, size in bytes |
| With a history | commits, people, created, last changed, main author (who changed it most often), last author |
| Without one | created, last saved, owner, permissions |

Use them like any other column: search, sort, filter, color, size, or put them on an axis.

With a history the dates come from that, since the disk only knows when a file was fetched.
"Created" is then the first commit that has the file. Without one, a date can also be **time**, in
a **Timeline** tool, to replay how it filled up. Windows doesn't tell the owner, and some
disks don't know when a file was created.

Everything else works on files too. **Communities** finds the parts a codebase really
has, **Dependencies** finds its layers and circles, and **Key nodes** finds the files
that hold it together.

### Which imports are found

JavaScript, TypeScript, Vue, Svelte, Rust, Python, C, C++, Objective-C, Java, Kotlin,
Scala, Go, PHP, Ruby, Perl, Lua, shell, CSS, Sass, HTML, Dart, Protocol Buffers, Zig, COBOL,
Fortran, Pascal, Ada and assembler. Files in other languages show without imports.

The app looks for the lines that import something and works out which file is meant,
without running or building the code. Imports put together while a program runs aren't
found. Where several files
fit equally well, there's no link. In Java, classes of the same package use each other
without an import, so that isn't seen either. In Rust, names written out in the code count too,
such as `ignore::WalkBuilder::new()`. In TypeScript and JavaScript, names of your own work if they're
in `paths` or `baseUrl` in a `tsconfig.json`, or `imports` in a `package.json`. So do packages of the
same repository, `@/` and `~/`. Those set only in Vite or webpack aren't read.

**Save** keeps all of this in the `.network` file: names of authors or owners, and the first line of
each commit's message. Think of that before you share one. Email addresses aren't read.

## Go through a network's history

A network can have several versions, such as a project's dependencies over the years.

- **From Git:** open a `Cargo.lock`, a table or a network that's in a Git repository, then add
  a **Git** tool and press **Load Its History** in it. **File > Load Its History** does it right away. Every commit that changed the file is a version, and so is the file
  as it is now if that isn't committed. This needs Git on your computer.
- **From files:** choose or drop several files at once, or name them on the command line. They're put in order of their names,
  with 9 before 10.

The **Timeline** tool then shows how much each version changed. **Play** goes through
them. Click or drag on the bars to go to any. The left and right arrow keys go one at a time,
wherever you are. Nodes stay in the same place, so you can see what comes and goes.

Everything else is about the version you're looking at: the table, the links and what you
find. When you go to another one, what you found is marked as out of date; find it again
to see how it differs. **More** in the Inspector tells in which versions a node was.

- From Git it follows the branch you're on. What came in with a merge is one version.
- A file that was renamed has its history only since then.
- **Link by Similarity**, **Link by ID or Name** and **time** don't work in a network with versions yet.

**Save** keeps all versions in the `.network` file.

### Compare two versions

In the **Timeline** tool, check **Compare with** to see what's different between the version you're looking at and
another. Type that one's number, choose **The one before**, or hold Shift and click on the
bars. It stays the same while you go to other versions or play them.

Colors show what appeared, what's gone and what was updated; what's gone is still drawn, in
its old place. Links that came or went stand out in the same colors. A list next to
the tools has it all, always from the earlier version to the later. Click a line to go there. **What's
different** closes the list and brings it back.

**Compare communities** finds the groups in both versions, and lists the nodes that went to
another. When a group splits, its largest part counts as the old one. The search is
partly down to chance, so nodes it isn't certain about are only counted. In generated
networks with clear communities, nearly every node that was moved was found, and nine in ten
reports or more were right. Without clear communities, expect more mistakes.

What you find elsewhere is still about the version you're looking at, without what's gone.

## Find connections

Select a node and press **More** in the Inspector to see everything known about it. Behind each detail is the
number of other nodes that share it. Check one, and lines go to all of them, in the color
of that detail's name. That also [pins](#pin-what-you-find) the node, so you find it again by its gold ring.
What a **Table** tool made of a detail is right below it, and comes first while the Inspector is small.

- **Words** match when they're the same, whatever their capitals.
- **Dates, numbers and places** match when they're near. How near is up to you: check one
  and set **within**. A place is latitude and longitude together.
- With several checked, choose whether nodes have to match on **any** or **all** of them.
- **Matches** lists the nodes, most alike first. Sharing something rare counts for more:
  the same minute says a lot, the same country hardly anything.
- Checks stay on when you go to another node, so you can follow a trail by clicking.

At most 2,000 lines are drawn: the most alike, then an even sample of the rest. The
numbers always count everyone, including nodes that aren't shown just now.

A match is only a lead. Two nodes can share a detail by chance, and a common detail will
match thousands.

These lines belong to the selected node, and aren't links: they don't affect the layout.

Press **Link every node like this** to do the same for everyone. That puts a **Link by Similarity** tool with your
checks in the node graph.

## Make links

Every link comes from a tool in the [node graph](#filter-with-the-node-graph). Take the tool out, and its
links go. Choose one under **Add**:

| Tool | What it links |
|---|---|
| **Links from File** | What the file links. It's there from the start if the file has any. |
| **Link by ID or Name** | A row to the one it names, like an employee whose `manager` is another row's name, or whose `manager_id` is another row's `id` |
| **Link by Similarity** | Nodes with something in common, or nearly: the same city, or dates within a day |
| **Rust**, **TypeScript** and other languages | Files in that language to those they import |
| **Imports** | The same for every language at once |
| **Changed Together** | Files that the same commits keep changing |

- **Several can work side by side.** Put one after the other. When two tools link the same pair, it gets one link,
  from the first tool that has a direction, or else from the first tool. The other says how many it left out.
- **A tool links only what's wired into it.** Put a **Filter** before it to link just those. With nothing wired in
  it makes no links.
- **Analyses and filters see all links**, wherever they are in the graph. So a tool that makes links can't come after one
  that depends on links, such as **Near Selection** or a filter on what an analysis found. It then says so.
- **The Inspector** lists the links of a node by the tool that makes them. In the **Table**, the columns that count links come
  last, in a weaker color, because they aren't in your data. So do details that a tool worked out, with its name
  next to them. The dot in front of each name has the color of its node.

About **Link by Similarity**:

- Choose whether nodes have to match on **any** of the details or **all** of them.
- A million links is the most. For more, choose something rarer, set a smaller distance, or match on **all**.
- Rare matches make stronger links, so **% of links** in the **Result** tool keeps those longest.
- These links have no direction, so **Dependencies** leaves them out. For something that depends on something else, use
  **Link by ID or Name**.
- **by links** in the **Layout** tool then groups nodes by what they share. Usually many nodes have no
  links at all; check **hide … without links** in the **Result** tool to leave them out.

Tools are saved with the project, and make the same links when you open it. Projects from before get the tools for the links
they have.

## Find patterns

**Communities**, **Key Nodes**, **Anomalies** and **Dependencies** are tools in the
[node graph](#filter-with-the-node-graph). Choose one under **Add**, and press **Run**.

- **Each works on what's wired into it.** Put a filter before it, and only those nodes and the
  links between them count. For example, **Communities**, then a click on one of them, then
  **Key Nodes** finds the key nodes of that community.
- **The tool shows the first few results.** Click one to go there. **Show All** opens the whole list
  beside the graph.
- **Results are details of the nodes**, so a **Filter** after the tool can use them, and so can
  the table, colors and axes.
- **After you've run one, it keeps up by itself** when what's wired in or its settings change, if it takes
  less than about half a second. Otherwise it says **out of date**, until you press **Run Again**. It also waits for
  you if a filter before it uses its own results, since that could go around forever.

There's one of each. Taking it out leaves what it found.

## Find communities

The **Communities** tool looks for groups of nodes with more links between them than chance
would give. It works on any links, whichever tools make them, and stronger
links count for more. Direction doesn't matter.

- Each community is named after its busiest node, with its size and how **certain** it is:
  how much of it comes back when the search is repeated from other random starts.
- Where most of a community shares a detail that's rare elsewhere, the list says so, such
  as "97% region: America".
- Click one to show only its nodes. Click it again to show everyone.
- **Detail** sets how fine the groups are. Higher finds more, smaller ones.
- The **score** is compared with the same search on shuffled links. Random links have some
  groups too, so a score near that means there's little to see, and the app says so.

The result is two ordinary columns, **found community** and **community certainty**. You can
color by them, put them on an axis, search them and save them. They're marked as out of date
when the links or the nodes wired in change.

Communities are a way of looking, not a fact: another level of detail gives other groups.

## Find key nodes

The **Key Nodes** tool ranks nodes in three ways, and lists the links that something hangs on:

- **Paths:** how many of all shortest paths go through a node. High ones connect groups
  that would otherwise be far apart, even if they have few links themselves.
- **Influence:** a node's share, which is higher if influential nodes link to it. In a
  network of dependencies, that's what everything ends up relying on.
- **Cuts off:** how many nodes would lose touch with the rest if this one were gone.
- **Links:** the same for a single connection between two nodes.

Click a line to go to that node. The Inspector then says how much depends on it.
Nodes are sized by paths afterward; **Size by**, in an **Appearance** tool, changes that to links or any
column of numbers.

Only influence looks at the direction and strength of links. The others follow links both
ways, so for dependencies "cuts off" doesn't mean "would break". In big networks, paths start
from a random sample of nodes, and the list says so.

## Find the odd ones out

The **Anomalies** tool looks for what doesn't fit, and says why.

- **Links** between groups that otherwise hardly touch, such as the only link between two
  busy teams.
- **Nodes** linked outside their group far more than the rest of it, such as an airport
  listed under Asia that flies almost only to Europe.

Choose the **groups** to compare with: communities you found, or any category in your data.
Click a line to go there; the reason is in the Inspector, under **More**. The table gets two
columns, *odd links* and *oddness*, blank for everything that's normal.

These are leads to check, not verdicts: there may be a good reason for them. The app only
reports what's both far from usual and very unlikely by chance, allowing for how much it
tests. So in small networks it may find nothing, even where something is odd.

## Pin what you find

Select a node and press **Pin** to keep it, with a note on why it matters. Odd links have
their own **Pin** button. If the app knows why something is odd, the note starts with that
reason, so you keep the evidence even if you later compare other groups.

- The **Pins** tab lists them all, each with its note. Click one to go there. **List** in a **Filter** tool for **pinned** opens
  the tab too.
- In the 3D view they're gold and named, as far as there's room for names.
- **Unpin**, in the tab or the Inspector, takes one off, and **Undo** in the tab brings back the last one, note included.
- **Copy all** copies every pin and note as Markdown, to paste in a document.

Pins are saved in the `.network` file.

## See what depends on what

The **Dependencies** tool sorts a network of dependencies from the ground up. Nodes that need nothing
are in layer 0, and every other node is one layer above the highest it needs. A `Cargo.lock`
suits this best, but any links with a direction will do.

- Set **links lead to** first, so the app knows which way links point. In a `Cargo.lock`
  it's what's needed.
- **Arrange in layers** makes height the layer, while links decide the rest. That's **along axes** in the **Layout**
  tool, with **layer** for y and **links** for x and z.
- **Needed by** and **Needs** count nodes directly or through others. Nodes are sized by how
  many need them.
- **Circles** are nodes that all need each other. They share a layer. If most of the network
  is one circle, there's hardly any order to find. The app says so, and leaves the sizes alone.

Select a node and choose **What needs it** to show only what would be affected if it broke,
or **What it needs** for the reverse. The choice stays on while you go from node to node.
Click it again to show everything.

This assumes that everything needed is really needed: the app can't tell an optional
dependency from a vital one. Links from **Link by Similarity** have no direction, so they're left out.

## Filter with the node graph

Choose the **Node Graph** tab, or press `Cmd+G` (Mac) or `Ctrl+G`. Each tool takes some nodes
and passes on others, and shows how many. The network changes as you build.

| Tool | What it does |
|---|---|
| **Data** | Says what's open, and passes on all of it |
| **Table** | Has columns of your choice, to [turn them into something else](#turn-columns-into-something-else), like text into x and y |
| **Filter** | Keeps nodes by name, number of links, any detail, or whether they're selected or pinned. Dates can be a year, a month or a day. |
| **Folder** | Keeps the files in one folder, and lists all folders to choose from |
| **Git**, **Mercurial**, **Subversion**, **CVS** | Brings in the [history of the open folder](#look-into-a-codebase) |
| **Search in Files** | Keeps files with some [text in them](#search-inside-files) |
| **Near Selection** | Keeps the selected node and what's linked to it, and follows as you select others |
| **Add Linked Nodes** | Adds what's linked: anything, what's needed, or what needs it |
| **Combine** | Takes two sets: nodes in both, in either, or only in the first |
| **Invert** | Passes on what didn't come in |
| **Links from File**, **Link by ID or Name**, **Link by Similarity**, **Imports**, languages, **Changed Together** | [Make links](#make-links) between the nodes wired in, and pass all of them on |
| **Appearance** | Gives the nodes that come in a [color and size](#color-and-size), and passes them all on. Takes any number of wires. |
| **Layout** | Decides where nodes go: by links, by folder, on a globe, by orbit, along axes of your choice, or at random |
| **Timeline** | Which detail to [play through](#move-through-time), such as a date |
| **Communities**, **Key Nodes**, **Anomalies**, **Dependencies** | Look for [patterns](#find-patterns) among the nodes wired in, and pass them all on |
| **Result** | Fades or hides the rest, or gives the nodes a color. Also says how many links show, and whether nodes without links do. Takes any number of wires. |

**Appearance**, **Layout**, **Timeline** and **Result** take any number of wires, and get the nodes of all of them. In other
tools a new wire replaces the old one. While you drag a wire, it's in front of the
tools, and afterward behind them, where it's a faint dotted line.

**Fit All** zooms so that every tool is in view. Nothing else does, once a graph is open: when you add a tool with
**Add**, the graph only moves over as far as it takes to see it.

Tools arrange themselves in rows to suit the panel, until you move one. From then on they stay where you put them,
on a grid. **Tidy Up** puts them in order again, and **Undo** takes that back.

Lists of details show the first value next to each name, to tell what's in it.

### Several tests in one filter

**+** at the right of a **Filter** tool's title adds another test to it. A node has to pass all of them, like
"name contains `src/`" **and** "name does not contain `test/`". Click **and** to make it **or**: then one is
enough. That goes for the whole tool, so for a mix of both, use several tools.

### Color and size

An **Appearance** tool says how the nodes that come in look, and leaves others alone. It passes all of them on. Put
one right after a **Filter** to give what that keeps its own color and size, or lead several wires into one to
make them all look the same. A network opens with one that gets every node. It colors by a detail that sorts nodes into groups, or
by a measurement such as a temperature if there is none.

- **Lists of details** begin with what nodes are called, such as `id` or `name`. If those are numbers, they can go along an axis, too.
- **Color by** any detail, or by links. Or choose **custom color** and pick one below it.
- **Words** get a color each. Click one in the tool to choose another, and **Reset** there to go back.
- **Numbers and dates** run from blue, the lowest, through orange to red, the highest. Nodes without a value are gray.
- **Size by** links or a detail, or choose **custom value** and set it below. 1 is the size of nodes without links.
- **leave as is** keeps what a tool before it decided. New tools begin with that.
- **Communities** and the like change the **Appearance** tool that gets every node, and add one if there is none.

To change the colors of numbers and dates, use the bar in the tool:

- **Under each point** is the value that gets its color. It follows along while you drag the point.
- **Click the bar** to add a point there, up to 16.
- **Drag a point** to move it, for example to give more colors to where most values are.
- **Click a point** to choose its color, type its value, or remove it.
- **Reset colors** brings back the usual ones.

It also tells what the colors mean. It shows the main ones until you click **more**, and then up to 60. While you
filter, those with nothing left are faded and come last.

If several tools give a node a color or a size, one of them decides:

1. **In a row,** the last one does.
2. **Side by side,** the one with fewer nodes does. That way the selected node keeps its own color, even if it's
   also among a thousand others with another.
3. **With as many nodes,** the lower tool in the graph does.

**Filter** and other tools that can leave nodes out or add some have a ring at the right of their title. Click it to choose a color for
the nodes the tool passes on. The same rules go for those.

- **Nodes left out further on** still fade or disappear.
- **To color without leaving anything out**, don't lead the tool to **Result**.

### Layout and Timeline

A network opens with **Data**, **Layout**, **Appearance** and **Result** in a row. **Layout** and **Timeline** hold
settings for the whole network:

- They work the same wherever they are, and pass every node on. A filter before them changes nothing
  about them.
- There's one of each at most. Taking out **Layout** scatters the nodes at random, and taking out **Timeline** shows every
  moment at once.
- They follow along when something else changes a setting, like **Dependencies**.
- **Undo** takes back those changes too.

### Filter step by step

For example, to see what a change to one folder of a repository could reach, apart from tests:

1. **Add > Filter**: `folder`, `is in folder`, `src/engine`.
2. **Add > Add Linked Nodes**: `to what needs it`. Drag the number down to `all the way`.
3. **Add > Filter**: check `not`, then `name`, `contains`, `test`.

### Search inside files

In a repository or folder, press `Cmd+Shift+F` (Mac) or `Ctrl+Shift+F`, or choose **Add > Search in Files**, and type.
Files with that text pass on, and the others fade.

- **case** makes capitals matter, **word** finds only whole words, and **pattern** takes a
  [regular expression](https://docs.rs/regex/latest/regex/#syntax), such as `TODO|FIXME`.
- **not** keeps the files without it. Those that can't be searched are among them.
- **Show All** lists the lines beside the graph, for files that got through the tool. Click one to go to
  its file.
- It's a tool like any other: put a filter before it to search one folder, or **Add Linked Nodes** after it
  to see what uses the files it found. For files with two texts, put two in a row.

Each line is searched by itself, so nothing is found that goes on on the next one. Files that aren't
text or are larger than 2 MB are left out, and **Show All** says how many.

With a history it searches what's been committed, up to the latest commit that was there when it was read,
also while you look at an earlier version. Without one it searches the files as they were when
you first searched.

A project doesn't say where its files are, since you may give it to others. The app remembers
that on your computer, and asks with **Choose Folder** if it doesn't know.

### Other ways to filter

**Clicks elsewhere add tools too.** Choosing a community, a circle, **What it needs** or
**What needs it** adds a tool right before the result. Another community changes that tool, and
other choices join it, to show only what's in both. The same click again takes the tool out. **Only this**, on
the Inspector of a folder, chooses that folder in the **Folder** tool.

**Working with tools:**

- **Add** puts a tool right before the result. To put one elsewhere, right-click the background,
  or drag a wire from a dot and let go over empty space. It goes where you clicked or let go.
- Drag a tool that has no wires yet over a wire, and let go once the wire lights up. The tool is then part of it.
- A wire lights up when the pointer is close enough to right-click it.
- Right-click a wire and choose **Inject** to put a tool into it. On a tool, **Inject** puts another right
  after it. What comes after moves along if there isn't room.
- Lead as many wires into **Result** as you like. It takes the nodes from any of them, and
  no wire replaces another. It says how many there are, since one can run behind other tools. If one of them brings everything, nothing is left out: take that wire out to
  see only what the others bring.
- Other inputs take one wire, so a new one replaces it. For nodes that are in both of two sets, or
  only in one, use **Combine**.
- A tool added or clicked in before a **Result** with several wires takes over all of them.
- **What a tool did goes with it** when you take it out: links, colors, positions, communities and so on. **Undo** brings
  back both. Without **Data**, or a wire into **Result**, there's nothing to see.
- **The switch** next to a tool's **×** turns just that tool off. Nodes go through it as if it weren't there: a filter keeps
  everything, links and communities go away, and nodes that were colored by them are gray. Its settings stay, and so does
  everything that went by it. Switch it on, and it's all back. Projects keep which tools are off.
  With **Data** or **Result** off, there's nothing to see.
- Take a tool out with its **×**, or with **Delete** when you right-click it. The tools beside it are joined.
  **Delete** on a wire takes out just that wire.
- **Undo**, or `Cmd+Z` (`Ctrl+Z`), takes back changes to the tools.

A tool that can't work says why, and passes nothing on. A result with no other wires then does nothing. The graph works along with
the table's search, and follows you through versions. It's saved with the project.

### Use a node graph again

**File > Save Node Graph…** writes the tools, their wires and their settings to a small file, without your data. The
values you typed into tools are in it, and so are names of nodes you picked with **Only these**.

**File > Open Node Graph…** uses such a file with whatever is open. You can also drop it on the window.

- **What it finds is new.** Links, communities, layers and so on are worked out for this data, for every analysis
  that had been run when the graph was saved.
- **Columns go by name.** A tool that needs one this data doesn't have says so, and you can choose another.
  Missing ones for colors, sizes, axes and time are listed at the bottom of the window.
- **Undo** brings back the graph you had.

## Choose what decides positions

In the node graph, choose **along axes** in the **Layout** tool. Each of x, y and z can then be:

- **links**: linked nodes pull together. Hover over it once it's chosen to see what the links were made from
- **flat**: every node is level
- **random**: nodes are spread out, which means nothing but keeps them apart. The same nodes always go to the same
  places. The more nodes, the further out they go, so that they stay about equally far apart.
- **any column**, with its values marked along a line

The axes meet at zero. If a column doesn't go that far, they meet at its end nearest to zero, and for dates and
words, where it begins.

You can mix them. With a date along x and the rest from links, clusters spread out along
a timeline. For a flat map of places on Earth, choose longitude for x, latitude for y and **flat** for z.
Distances then keep their proportions.

- **Dates** can go by the hour, the day of the week or the month alone, to look for
  patterns that repeat.
- **Words** are evenly spaced, with the commonest first.
- **log** makes each power of ten equally long, for numbers that run from tiny to huge.
  It's checked for you when a column needs it, and leaves out anything that isn't above 0.
- **Nodes without a value** for one of the axes are hidden and counted.
- **separate overlapping nodes** moves nodes at the same spot slightly, so you can see how many there
  are. Uncheck it for exact places. It's there for **on a globe** too, and for **at random**, where it keeps nodes from
  being right on top of each other.

### Put places on a globe

Choose **on a globe** in the **Layout** tool, then the columns for **longitude** and **latitude** below it. The app begins
with those that look like degrees, but any column with numbers can be chosen, in any data. Nodes without a
real place are hidden and counted.

### Make room between nodes

When everything sits on top of each other, stretch it out: hold Shift and scroll in the 3D view. Nodes stay as large
as they are and only their distances change, which isn't the same as zooming in. What's in the middle of the view stays there.

The **Layout** tool has the same as numbers, from ×0.05 to ×200: next to x, y and z **along axes**, and after **Scale** for
every other layout. So you can also stretch a globe, or nodes at random. Drag a number, or click it and type. ×1 is the usual size.

- **lock scales**, for **along axes** and **on a globe**, keeps x, y and z equal. It's checked to begin with. Every
  other layout has one scale for all three.
- Unchecked, each axis has its own. Shift-scroll then changes the axis closest to the pointer. If axes are
  drawn, that one lights up while you hold Shift.
- Projects keep the scales, and so does a node graph saved by itself. **Undo** takes a change back.

## Move through time

To see how things changed, go through time. Add a **Timeline**
tool, and choose a date or number column in it. The bars in the
tool then show how much there is at each moment, with quiet times drawn a
little taller than they really are. Press **Play**, or drag along them. There are
two ways to go through time:

- **everything so far** shows all nodes up to that moment, so the picture builds up.
- **only this slice** shows just one stretch of time, and hides the rest. Set how long it is with the slider, or drag its
  left edge in the bars. When you press **Play** it moves along, like a film.

A link shows only while both its nodes do. Nodes without a time never show, and the tool
counts them. Time doesn't move anything, so any arrangement can be played.

## Move around

| Do this | To |
|---|---|
| Drag | Orbit |
| Click the cube | Look from that side or corner |
| Right-drag, or Shift-drag | Pan |
| Scroll or pinch | Zoom |
| Shift-scroll | [Make room between nodes](#make-room-between-nodes), or bring them closer together |
| Click a node, its name, or a row in the table | Select it and highlight its links |
| Click a folder's name | Select the folder and highlight the links that lead out of it |
| `Cmd`-click (Mac) or `Ctrl`-click any of those | Add it to the selection, or take it out |
| `Cmd`-drag (Mac) or `Ctrl`-drag in the 3D view | Select more nodes by dragging around them |
| Shift-click a row in the table | Select every row from the last one clicked |
| Click a column's name | Sort by it; again to reverse |
| `F` | Bring everything into view |
| `Shift+F`, or **Fly** beside the cube | [Fly through the network](#fly-through-the-network) |
| `Esc` | Stop flying, or clear the selection |
| Left and right arrow | Go to the version before or after |
| `Cmd+F` (Mac) or `Ctrl+F` | Search. `Enter` goes to the first result. |
| `Cmd+O` or `Ctrl+O` | Open. With Shift, open a folder. |
| `Cmd+S` or `Ctrl+S` | Save. With Shift, save as another file. |
| `Cmd+Shift+F` or `Ctrl+Shift+F` | Search inside files |
| `Cmd+B` or `Ctrl+B` | Close or open the Work Panel |
| `Cmd+I` or `Ctrl+I` | Close or open the Inspector |
| `Cmd+,` or `Ctrl+,` | Settings |

The view turns and zooms around the selected node, or around the center of the network
when nothing is selected. Selecting something brings it to the middle without zooming. Panning
moves it aside until you select something else or press `F`.

While the Inspector is there, what's selected is in the middle of the room beside it, so it stays in sight.
Drag the Inspector to the other side and the view follows.

The view only zooms by itself when you open something. To see all of it again, press `F` or choose **View > Fit All**.
**View > Fit the Selection** shows what's selected up close: a node with its direct connections (for more than 20,
the nearest nine in ten), several nodes, or a folder.

A search looks in names and details, and fades everything it doesn't find.
Links fade toward those nodes, and so do folders, colors in the legend and lines in the lists that
have nothing left. The node graph does the same.

Selected nodes and their links show through whatever is in front of them.

### Fly through the network

Click **Fly** beside the cube, press `Shift+F`, or choose **View > Fly**. The mouse pointer is captured until you
click a node or press `Esc`, and moving the mouse looks around.

| | |
|---|---|
| `W`, `A`, `S`, `D` | Forward, left, back and right |
| `Q`, `E` | Down and up |
| `Shift` | Four times as fast |
| Click | Select the node in the middle of the view, and stop flying. The view stays where it is, with the pointer on that node. Hold `Cmd` (Mac) or `Ctrl` to add to the selection and fly on. |
| `F` | Go to the selection, or to where everything is in view |

You go slower the closer the nearest node is. After `Esc`, the view turns around what's ahead of you, and the
pointer is back where it was. Going to another app or using a shortcut such as `Cmd+S` also ends the flight.

### Select several nodes

Hold `Cmd` (Mac) or `Ctrl` and click nodes, or drag around them. Dragging takes those behind others too, but
none that are hidden or faded. In the table, Shift-click takes every row in between, so you can search,
click the first row and Shift-click the last. A folder adds all its files.

The view waits until you let go of the key, then moves to show them all, and turns around their middle.
The Inspector says how many links they have, between them and to others, and what they all have in common.

- **Select Linked** adds every node that a line leads to: by a link, or as a match for a detail you checked. It's there
  for a single node too. Press it again to go one step further.
- **More** lists them. Click one to select only that, or its **×** to leave it out.
- **Only these** adds a tool to the node graph that fades the rest.
- **What they need** and **What needs them** follow links from all of them.
- **Pin all** pins each of them, up to 50.
- In the node graph, a **Filter** tool for **selected** passes on just those, for an analysis or an **Appearance** tool.

## Read the picture

- **Panels** scroll sideways as well as down: swipe with two fingers, or hold Shift and scroll.
  Drag the edge of a panel to resize it, or the edge of a table heading to widen its column.
- **Color** is the detail chosen as **Color by** in an **Appearance** tool. Its 1,000 commonest values get a
  color each; the rest are gray. The colors are random but always the same, and similar ones are kept away from each other
  in the list. With hundreds of them some do look alike, so point at a node to be sure.
- **Position** means whatever the axes say. From links, it has no meaning of its own: only
  being near or far does, roughly.
- **Size** grows with a node's number of links, unless **Size by** says otherwise.
- **Names** are those of the largest nodes, what a search found, or the selected node's
  neighbors.
- **% of links** keeps the strongest. Lower it when the middle turns to haze.

## Sample data

This is what the app opens with the first time: 2,000 made-up rows, all at random and without links. Links only come
from tools, such as [**Link by Similarity**](#make-links). **File > Generate Sample Data** makes more of them, up to a million. The same
seed always gives the same rows; it starts at 42.

| Column | What's in it |
|---|---|
| **id** | 1, 2, 3 and so on |
| **int1** | Whole numbers from 0 to the number of rows, so each is the **id** of some row, apart from 0. [**Link by ID or Name**](#make-links) can link by it. |
| **int2** | Whole numbers from -1000 to 1000 |
| **int3** | Any whole number that fits in 32 bits: about -2.1 to 2.1 billion |
| **float1** to **float3** | Numbers from -1 to 1. They decide x, y and z at first, in the **Layout** tool. |
| **string1** | Six hexadecimal digits, which are a color |
| **string2** | Eight letters |
| **string3** | A point, like `Point(-122.3321, 47.6062, 81.5043)`. x and z are from -180 to 180, y from -90 to 90, so x and y can be a longitude and latitude. |
| **time_stamp** | A moment from 2020 to 2025, like `2022-08-29T06:03:07Z`, as plain text. Some come in [bursts](#bursts-of-time-stamps). |

**Colors in the data:** if every value in a column is six hexadecimal digits, with or without a `#`, **Color by**
that column gives nodes exactly those colors.

### Bursts of time stamps

About half of the rows are close together in time. In every 2,000 rows there are:

| How close | How many | Rows in each, about |
|---|---|---|
| Exactly the same moment | 10 | 4 |
| Within 1 minute | 5 | 40 |
| Within 10 minutes | 5 | 40 |
| Within an hour | 5 | 40 |
| Within a day | 5 | 40 |
| Within a week | 5 | 40 |

The other rows are anywhere in those six years.

### Turn columns into something else

In a **Table** tool, choose a column, then what to turn it into. The list of columns has an example of what's in each. What
comes of it is added as new details, and the column itself stays as it is. **+** in the tool's title adds another column,
and **×** after a line drops that one.

| Choose | To get |
|---|---|
| **INT** | A whole number: the first one in a text, or a number rounded |
| **FLOAT** | The first number in a text |
| **XY**, **XYZ** | The first two or three numbers, as x, y and z |
| **RGB**, **RGBA** | Red, green, blue and how opaque it is, and a **color** to choose under **Color by**. Reads `ff8000`, `#ff8000`, `rgb(255, 128, 0)` and `255, 128, 0`. |
| **TIME** | A date, with or without a time. Also from numbers that count the seconds or milliseconds since 1970. |
| **TIME PARTS** | The same date, and its **year**, **month**, **day**, **weekday**, **hour**, **minute** and **second**, each as a detail of its own. Hours and what follows are left out if there are only dates. |
| **TEXT** | Text, so that nodes can be colored by it |
| **all numbers** | Every number in a text, up to 8 |

In the sample, choose **string3**, then **XYZ**. That makes **string3 x**, **string3 y** and **string3 z**. Use them like any other
detail: along an axis, for sizes or in a filter. For the time, press **+**, and choose **time_stamp** and **TIME**. Then add a **Timeline** tool, choose
**time_stamp time** there, and press **Play** to see the rows appear one after the other.

- Every row is read, wherever the tool is in the graph.
- The new details go when you choose **as it is**, drop the line, or take out the tool.
- Point at the names of the new details to see their lowest and highest values.
- **«** at the right of the tool's title hides the list of new details, so that the tool takes less room. **»** brings it back.
- For two things from the same column, choose it on two lines.
- Numbers can be anywhere in the text: `(1, 2, 3)`, `5km` or `POINT (-122.3 47.6)`. Codes like `3f7a00` only count as colors.
- If **XY** gives points on Earth, **on a globe** in the **Layout** tool works too.
- Dates can look like `2020-03-04`, `3/4/2020 5:30 PM` or `4.3.2020`. The year needs four digits. Times with a time zone
  are turned into UTC. For `3/4/2020`, the month comes first, unless other dates in the column only make sense the other
  way around.
- When you open a CSV file, columns with only dates are read as dates already. Choose **TIME PARTS** to split those up too.
- It doesn't work in a network with versions, where each version's file decides which columns there are.

## The solar system

**File > Examples > Solar System** opens it: the Sun, its
planets and dwarf planets, their moons, and about 3,400 asteroids and other small bodies. Each
is linked to what it orbits, by a **Link by ID or Name** tool that reads the column **orbits**. The numbers are from NASA/JPL, by way of
[Wakusei Planets](https://github.com/n3rdw1z4rd/mulapin/blob/main/examples/solar-system/README.md).

Bodies are in the directions where they were on 9 June 2026. **Distances aren't to scale**, or the planets
would be lost in empty space: those from the Sun are squeezed, and those of moons are stretched. For the
real ones, look at **distance (AU)**. For moons, directions are only roughly right, and
four of them have no known place on their orbit in this data.

Things to try:

- Find `Jupiter` in the **Table** and select it, to see its moons around it.
- Add a **Filter** where **kind** is `moon`, or a **Dependencies** tool, which finds that moons need
  planets and planets need the Sun.
- In **Layout**, choose **along axes** and put **distance (AU)** along x and **inclination** along y. Check **log** for the distance.
  The belts and the gaps between them appear.
- Set **% of links** to 100 to see the links of the asteroids too. At first only
  those of planets and moons show.

## Options

```bash
cargo run --release -p mulapin -- --nodes 20000 --links 60000 --seed 7
```

That makes up a network with links, to measure speed with. `--rows 5000` makes up sample data instead.

`--help` lists them all.

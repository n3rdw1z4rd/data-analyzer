# The node graph

If you see it in the 3D view, a tool put it there. Each tool does one thing, and wires pass nodes from one to the next.

## The tools

Choose the **Node Graph** tab, or press `Cmd+G` (Mac) or `Ctrl+G`. Each tool takes some nodes
and passes on others, and shows how many. The network changes as you build.

| Tool | What it does |
|---|---|
| **Data** | Says what's open, and passes on all of it |
| **Table** | Has columns of your choice, to [turn them into something else](open-your-data.md#turn-columns-into-something-else), like text into x and y |
| **Filter** | Keeps nodes by name, number of links, any detail, or whether they're selected or pinned. Dates can be a year, a month or a day. |
| **Folder** | Keeps the files in one folder, and lists all folders to choose from |
| **Git**, **Mercurial**, **Subversion**, **CVS** | Brings in the [history of the open folder](codebases.md) |
| **Search in Files** | Keeps files with some [text in them](codebases.md#search-inside-files) |
| **Near Selection** | Keeps the selected node and what's linked to it, and follows as you select others |
| **Add Linked Nodes** | Adds what's linked: anything, what's needed, or what needs it |
| **Combine** | Takes two sets: nodes in both, in either, or only in the first |
| **Invert** | Passes on what didn't come in |
| **Links from File**, **Link by ID or Name**, **Link by Similarity**, **Imports**, languages, **Changed Together** | [Make links](links.md#make-links) between the nodes wired in, and pass all of them on |
| **Appearance** | Gives the nodes that come in a [color and size](looks.md#color-and-size), and passes them all on. Takes any number of wires. |
| **Layout** | Decides where nodes go: by links, by folder, on a globe, by orbit, along axes of your choice, or at random |
| **Timeline** | Which detail to [play through](looks.md#move-through-time), such as a date |
| **Communities**, **Key Nodes**, **Anomalies**, **Dependencies** | Look for [patterns](patterns.md) among the nodes wired in, and pass them all on |
| **Result** | Fades or hides the rest, or gives the nodes a color. Also says how many links show, and whether nodes without links do. Takes any number of wires. |

**Appearance**, **Layout**, **Timeline** and **Result** take any number of wires, and get the nodes of all of them. In other
tools a new wire replaces the old one. While you drag a wire, it's in front of the
tools, and afterward behind them, where it's a faint dotted line.

**Fit All** zooms so that every tool is in view. Nothing else does, once a graph is open: when you add a tool with
**Add**, the graph only moves over as far as it takes to see it.

Tools arrange themselves in rows to suit the panel, until you move one. From then on they stay where you put them,
on a grid. **Tidy Up** puts them in order again, and **Undo** takes that back.

Lists of details are alphabetical, and show the first value next to each name, to tell what's in it.

## Work with tools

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

## Several tests in one filter

**+** at the right of a **Filter** tool's title adds another test to it. A node has to pass all of them, like
"name contains `src/`" **and** "name does not contain `test/`". Click **and** to make it **or**: then one is
enough. That goes for the whole tool, so for a mix of both, use several tools.

## Filter step by step

For example, to see what a change to one folder of a repository could reach, apart from tests:

1. **Add > Filter**: `folder`, `is in folder`, `src/engine`.
2. **Add > Add Linked Nodes**: `to what needs it`. Drag the number down to `all the way`.
3. **Add > Filter**: check `not`, then `name`, `contains`, `test`.

## Layout and Timeline

A network opens with **Data**, **Layout**, **Appearance** and **Result** in a row. **Layout** and **Timeline** hold
settings for the whole network:

- They work the same wherever they are, and pass every node on. A filter before them changes nothing
  about them.
- There's one of each at most. Taking out **Layout** scatters the nodes at random, and taking out **Timeline** shows every
  moment at once.
- They follow along when something else changes a setting, like **Dependencies**.
- **Undo** takes back those changes too.

## Use a node graph again

**File > Save Node Graph…** writes the tools, their wires and their settings to a small file, without your data. The
values you typed into tools are in it, and so are names of nodes you picked with **Only these**.

**File > Open Node Graph…** uses such a file with whatever is open. You can also drop it on the window.

- **What it finds is new.** Links, communities, layers and so on are worked out for this data, for every analysis
  that had been run when the graph was saved.
- **Columns go by name.** A tool that needs one this data doesn't have says so, and you can choose another.
  Missing ones for colors, sizes, axes and time are listed at the bottom of the window.
- **Undo** brings back the graph you had.

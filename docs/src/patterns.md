# Find patterns

**Communities**, **Key Nodes**, **Anomalies** and **Dependencies** are tools in the
[node graph](node-graph.md#the-tools). Choose one under **Add**, and press **Run**.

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

## See what depends on what

The **Dependencies** tool sorts a network of dependencies from the ground up. Nodes that need nothing
are in layer 0, and every other node is one layer above the highest it needs. Packages,
files that import each other and tasks suit this best, but any links with a direction will do.

- Set **links lead to** first, so the app knows which way links point. For packages and
  imports it's what's needed.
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

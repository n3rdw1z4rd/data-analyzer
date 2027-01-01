# Links

Links show what belongs together. Some data comes with them. For the rest, look at what nodes have in common.

## Find connections

Select a node and press **More** in the Inspector to see everything known about it. Behind each detail is the
number of other nodes that share it. Check one, and lines go to all of them, in the color
of that detail's name. To find the node again later, [pin](patterns.md#pin-what-you-find) it.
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

Every link comes from a tool in the [node graph](node-graph.md#the-tools). Take the tool out, and its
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

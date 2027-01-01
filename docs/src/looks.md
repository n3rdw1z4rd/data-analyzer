# Arrange and color

Two tools decide how everything looks: **Layout** says where nodes go, and **Appearance** how they look. Both are there when you open something.

## Color and size

An **Appearance** tool says how the nodes that come in look, and leaves others alone. It passes all of them on. Put
one right after a **Filter** to give what that keeps its own color and size, or lead several wires into one to
make them all look the same. A network opens with one that gets every node. It colors by a detail that sorts nodes into groups, or
by a measurement such as a temperature if there is none.

- **Lists of details** are alphabetical. What nodes are called, such as `id` or `name`, is among them, and can go along an axis if it's a number.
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

## Put places on a globe

Choose **on a globe** in the **Layout** tool, then the columns for **longitude** and **latitude** below it. The app begins
with those that look like degrees, but any column with numbers can be chosen, in any data. Nodes without a
real place are hidden and counted.

## Make room between nodes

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

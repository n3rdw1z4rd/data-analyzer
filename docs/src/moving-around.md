# Move around

| Do this | To |
|---|---|
| Drag | Orbit |
| Click the cube | Look from that side or corner |
| Right-drag, or Shift-drag | Pan |
| Scroll or pinch | Zoom |
| Shift-scroll | [Make room between nodes](looks.md#make-room-between-nodes), or bring them closer together |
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

## Fly through the network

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

## Select several nodes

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

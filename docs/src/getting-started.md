# Getting started

## Get the app

Look for your system's file under [Releases](https://github.com/n3rdw1z4rd/mulapin/releases):

| System | File | Works on |
|---|---|---|
| Mac | `.dmg` | Apple silicon (M1 or later) with macOS 11 or later |
| Windows | `.exe` | 64-bit Windows 10 or later |
| Linux | `.deb` | Ubuntu 24.04, Debian 13, or later |

The packages aren't signed, so a Mac refuses the app the first time, and Windows may warn you.
[Packages](packages.md#open-a-package-you-downloaded) says how to open it anyway.

Nothing there for your system? [Build it yourself](#build-it-yourself); that's one command once Rust is installed.

## A first look

The app opens with [made-up rows](samples.md), all at random. There's more to discover in the solar system:

1. **Open it** with **File > Examples > Solar System**. Every body is a node, and a link leads to what it orbits. Drag to
   turn the view, and scroll to zoom.
2. **Find something.** Press `Cmd+F` (Mac) or `Ctrl+F`, type `Jupiter` and press `Enter`. The Inspector shows what's known about it, and **More** shows
   the rest. Press **Clear** next to the search to see everything again.
3. **Go closer** with **View > Fit the Selection**, which shows Jupiter among its moons. `F` brings everything back into view.
4. **Filter.** In the **Node Graph** tab, choose **Add > Filter**. Set its detail to `kind`, and type `moon`. Everything else fades.
5. **Take the filter out** with the **×** in its title. What a tool did always goes with it.
6. **Arrange it another way.** In the **Layout** tool, choose **along axes**, and check **log** next to **distance (AU)**.
   Moons are close to what they orbit, so they're at one end, and what orbits the Sun is at the other.
7. **Keep what you found.** Select a node, press **Pin** and write why it matters. Then save it all with **File > Save**.

![The node graph on the left, with a Filter tool that keeps moons. In the 3D view on the right, the moons are in color and the rest is faded.](images/filter.webp)

Then drop a file of [your own](open-your-data.md) on the window.

## Find your way around

- **The menus** hold every command. Point at a gray one to see why it can't be used now.
- **The Inspector** is about the selected [nodes](moving-around.md#select-several-nodes) or folder, with a line to each. Drag it wherever it's out of the way.
  **More** shows everything there is to know.
- **Help > About** has links to the source code and this guide.
- **The cube** at the lower left of the 3D view turns along with it. Click a side to look from there, or
  one of its flat corners for a view at an angle. Drag it to orbit.
- **The Work Panel** has three tabs. **Pins** lists [what you pinned](patterns.md#pin-what-you-find), with your notes. **Table** lists the nodes; point at a column's name to see what kind of
  detail it is, and how many are different or missing. **Node Graph** begins with what's open, in the
  **Data** tool, and decides how everything is [arranged](node-graph.md#layout-and-timeline), [looks](looks.md#color-and-size) and is [filtered](node-graph.md#the-tools), and has
  the [tools](patterns.md) that find things.
  Its **Timeline** tool plays [versions](versions.md) and
  [time](looks.md#move-through-time). **Larger** fills the window with the panel.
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

## Save your work

**Save** keeps the network, its layout, your tools, pins and notes, and your view in one `.network` file. That's a
SQLite database, so other programs can read it too.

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

## Build it yourself

Install Rust with [rustup](https://rustup.rs), and [what your system needs besides](https://github.com/n3rdw1z4rd/mulapin#build-it-yourself). Then:

```bash
git clone https://github.com/n3rdw1z4rd/mulapin.git
```

```bash
cd mulapin
```

```bash
cargo run --release -p mulapin
```

The first build takes a few minutes, and the right version of Rust installs itself. To open something right away, add
` -- ` and its name. To install what you built like any other app, see [Packages](packages.md).

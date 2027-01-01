# Open your data

Choose **File > Open…**, drop a file on the window, or give its name on the command line.

| File | What it becomes |
|---|---|
| A folder | Any folder, with or without version control. Its files become nodes. See [Look into a codebase](codebases.md). |
| `.graphml`, `.gexf`, `.json` | A network from another program. See [Networks from other programs](#networks-from-other-programs). |
| `.csv`, `.tsv` | A table where each row is a link, or a node |
| `.xlsx`, `.xlsm`, `.xlsb`, `.xls`, `.ods` | A sheet from Excel or LibreOffice. See [Workbooks and databases](#workbooks-and-databases). |
| `.db`, `.db3`, `.sqlite`, `.sqlite3` | A table from an SQLite database |
| `Cargo.lock` | A Rust project's packages. A link means "depends on". |
| `.network` | A project you saved |

## Networks from other programs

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
  kept as columns, so the [**Layout**](looks.md#choose-what-decides-positions) tool can put nodes back where they were.
- In a GEXF file that changes over time, only the last value of each detail is read.

## Tables of links

The first row names the columns. `source` and `target` (or `from` and
`to`) hold the names of the two nodes. A table with just two columns is read this way
whatever they're called. A `weight` or `strength` column is optional:

```csv
source,target,weight
ann,bo,3
bo,cy,1.5
```

Rows that make no sense are left out. Click **to check** in the line at the bottom to see which.

The tool **Links from File** in the [node graph](node-graph.md#the-tools) shows them. Take it out,
and only the nodes are left.

The nodes are then laid out: linked nodes pull together, the rest push apart. You can
look around meanwhile, or stop it early. The same file always gets the same layout.

## Tables of anything else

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

## Workbooks and databases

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

## Turn columns into something else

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

# Look into a codebase

That's what **repo-analyzer** is for, an app of its own beside data-analyzer:

```bash
cargo run --release -p repo-analyzer -- path/to/a/repository
```

Or start it without a path, then choose **File > Open Folder…**, drop a folder on the window, or press the button in the middle. Every
file becomes a node, and files are linked by what they import.

| System | What's needed |
|---|---|
| Git, Mercurial, Subversion | A clone or working copy, and the program itself (`git`, `hg`, `svn`) |
| Subversion on a server | A working copy. Imports are only known for the latest version. |
| CVS, RCS | The repository's own folder, with the files that end in `,v`. No program is needed. |
| None | Any folder. There's only the present then. |

Nothing in a repository is run or changed.

- **Folders** are circles, one inside the other. Under **Analyze > Files and Folders**, click
  a folder to show only what's in it, and again to show everything. **Arrange > By Folder** brings this arrangement back after
  laying out by links.
- **Links are**, in the bar at the top, chooses between two kinds. **Imports** runs from a file to those it imports, includes, copies or calls.
- **Changes together** joins files that the same commits keep changing, stronger
  the more often. Commits with over 30 files are left out, since they say nothing about
  which belong together.
- **Hidden pairs** change together although neither imports the other. Click one to see
  the commits that changed both. It can be chance, so read those before you conclude
  anything.
- **Selection** lists what a file imports, what imports it, and its commits.
- **The strip** below the 3D view replays the history by day, week, month or longer,
  depending on how long it is. A file that was renamed stays the same node.

The rest works as in data-analyzer, and [Getting started](getting-started.md) explains it:
the table, the node graph, versions, comparison and pins. **Communities** finds the parts a codebase really
has, **Dependencies** finds its layers and circles, and **Key nodes** finds the files
that hold it together.

## Which imports are found

JavaScript, TypeScript, Vue, Svelte, Rust, Python, C, C++, Objective-C, Java, Kotlin,
Scala, Go, PHP, Ruby, Perl, Lua, shell, CSS, Sass, HTML, Dart, Protocol Buffers, Zig, COBOL,
Fortran, Pascal, Ada and assembler. Files in other languages show without imports.

The app looks for the lines that import something and works out which file is meant,
without running or building the code. Imports put together while a program runs aren't
found, nor are special settings such as `paths` in a `tsconfig.json`. Where several files
fit equally well, there's no link. In Java, classes of the same package use each other
without an import, so that isn't seen either.

**Save** keeps the first line of each commit's message in the `.network` file, but not who
wrote it.

## Dependencies over the years

repo-analyzer opens a `Cargo.lock` as well, and then **File > Load Its History** gets every
version of it from Git. See [Go through a network's history](getting-started.md#go-through-a-networks-history).

## What's in which app

| | data-analyzer | repo-analyzer |
|---|---|---|
| Folders and repositories | | yes |
| Tables, globe, axes and time, links by your own rule | yes | |
| A `Cargo.lock` | yes | yes, with its history |
| Communities, key nodes, layers, odd ones, comparison, node graph, pins | yes | yes |

Projects saved from a repository open in repo-analyzer only, including those saved while
data-analyzer could still open repositories.

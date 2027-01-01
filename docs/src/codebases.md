# Look into a codebase

![The files of this app in the 3D view: circles are folders, and bundles of links show which parts import which. The node graph beside it has a Rust tool that makes those links.](images/codebase.webp)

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

## What's known about a file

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

## Which imports are found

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

## Search inside files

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

# Go through a network's history

A network can have several versions, such as a project's dependencies over the years.

- **From Git:** open a table, a network or a list of packages such as `Cargo.lock` that's in a Git repository, then add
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

## Compare two versions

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

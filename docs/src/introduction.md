# mul.apin

A desktop app for investigating data in 3D: see how things are connected, find what isn't
obvious, and keep the evidence.

![The solar system in 3D: the Sun, planets with their moons, and belts of asteroids in the colors of their groups, above the node graph that arranges and colors them](images/solar-system.webp)

The name is from [MUL.APIN](https://en.wikipedia.org/wiki/MUL.APIN), a Babylonian catalog of stars and constellations from
about 3,000 years ago: people looked at scattered points, and saw how they belong together. Where dots don't work, as in
commands, it's `mulapin`.

It's early. Today it opens a `Cargo.lock`, any table or a whole repository, shows it in 3D, and
lets you explore, search and save it, up to about 100,000 nodes and 500,000 links.
It also finds communities, key nodes, dependency layers and odd ones out, and
keeps what you pin, with your notes. It can replay how a network changed, from Git or from
several files, and compare any two versions. Next come 4D and simulated quantum analytics. The
[plan](plan.md) has the details.

- [Getting started](getting-started.md): run it and find your way around
- [API reference](api-reference.md): the code, crate by crate
- [Source on GitHub](https://github.com/n3rdw1z4rd/data-analyzer)

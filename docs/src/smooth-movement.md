# Smooth movement

Half a million see-through links can take longer to draw than one frame lasts. On an
Apple M5 they ran at 10 to 19 frames a second, which looks jittery.

So while the view moves, the app draws an **even sample** of the links: as many as
the GPU can manage at 60 frames a second. Each is made less see-through to stand in
for the ones left out, which keeps the picture looking the same. When you stop, all
the links are drawn again.

It finds the right number by watching how long frames take, and starts looking again
when you zoom far enough to change the cost. Turn off **Fewer links while moving** to
always draw everything.

## Measure it

```bash
cargo run --release -p data-analyzer -- --bench
```

This orbits for about a minute, prints a table and quits. Keep the window in front.
The two *automatic* scenes are normal use, and decide whether the target is met. The
rest draw a fixed share of the links as fast as they can.

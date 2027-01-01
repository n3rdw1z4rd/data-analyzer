# Sample data

This is what the app opens with the first time: 2,000 made-up rows, all at random and without links. Links only come
from tools, such as [**Link by Similarity**](links.md#make-links). **File > Generate Sample Data** makes more of them, up to a million. The same
seed always gives the same rows; it starts at 42.

| Column | What's in it |
|---|---|
| **id** | 1, 2, 3 and so on |
| **int1** | Whole numbers from 0 to the number of rows, so each is the **id** of some row, apart from 0. [**Link by ID or Name**](links.md#make-links) can link by it. |
| **int2** | Whole numbers from -1000 to 1000 |
| **int3** | Any whole number that fits in 32 bits: about -2.1 to 2.1 billion |
| **float1** to **float3** | Numbers from -1 to 1. They decide x, y and z at first, in the **Layout** tool. |
| **string1** | Six hexadecimal digits, which are a color |
| **string2** | Eight letters |
| **string3** | A point, like `Point(-122.3321, 47.6062, 81.5043)`. x and z are from -180 to 180, y from -90 to 90, so x and y can be a longitude and latitude. |
| **time_stamp** | A moment from 2020 to 2025, like `2022-08-29T06:03:07Z`, as plain text. Some come in [bursts](#bursts-of-time-stamps). |

**Colors in the data:** if every value in a column is six hexadecimal digits, with or without a `#`, **Color by**
that column gives nodes exactly those colors.

## Bursts of time stamps

About half of the rows are close together in time. In every 2,000 rows there are:

| How close | How many | Rows in each, about |
|---|---|---|
| Exactly the same moment | 10 | 4 |
| Within 1 minute | 5 | 40 |
| Within 10 minutes | 5 | 40 |
| Within an hour | 5 | 40 |
| Within a day | 5 | 40 |
| Within a week | 5 | 40 |

The other rows are anywhere in those six years.

## Global trade

**File > Examples > Global Trade** opens it: about 6,000 years of trade as one network. Caravan roads, sea lanes, canals, railways,
pipelines and flights are linked to the places, goods, empires, companies and events they had to do with.

![Trade on a globe up to 1496, with the Silk Road selected and lines to what it joined. Below it, the Timeline in the node graph.](images/global-trade.webp)

Things to try:

- Press **Play** in the **Timeline** tool and watch the network grow, from a few Bronze Age routes to the whole globe.
- Find `Silk Road` in the **Table** and select it. The Inspector lists every city, good and empire on it, and **source** is where to read on.
- Add a **Filter**, check **not**, and set it to **kind** `is` `airport`. Press **+** and do the same for `Roman town`. What's left is the
  history by itself.
- After that, choose **by links** in **Layout**. Goods show up too, since they have no place on a globe, and
  sit between the routes that carried them.
- In **Appearance**, color by **mode** to tell caravans from ships and trains, or by **period**.

Years below 0 are BCE, and early ones are rough. Flights are from 2014. It's a selection, not a complete history:
[About this data](https://github.com/n3rdw1z4rd/mulapin/blob/main/examples/global-trade/README.md) has the sources, their
licenses and how far to trust it.

## The solar system

**File > Examples > Solar System** opens it: the Sun, its
planets and dwarf planets, their moons, and about 3,400 asteroids and other small bodies. Each
is linked to what it orbits, by a **Link by ID or Name** tool that reads the column **orbits**. The numbers are from NASA/JPL, by way of
[Wakusei Planets](https://github.com/n3rdw1z4rd/mulapin/blob/main/examples/solar-system/README.md).

Bodies are in the directions where they were on 9 June 2026. **Distances aren't to scale**, or the planets
would be lost in empty space: those from the Sun are squeezed, and those of moons are stretched. For the
real ones, look at **distance (AU)**. For moons, directions are only roughly right, and
four of them have no known place on their orbit in this data.

Things to try:

- Find `Jupiter` in the **Table** and select it, to see its moons around it.
- Add a **Filter** where **kind** is `moon`, or a **Dependencies** tool, which finds that moons need
  planets and planets need the Sun.
- In **Layout**, choose **along axes** and put **distance (AU)** along x and **inclination** along y. Check **log** for the distance.
  The belts and the gaps between them appear.
- Set **% of links** to 100 to see the links of the asteroids too. At first only
  those of planets and moons show.

## Options

For those who start the app from a terminal:

```bash
cargo run --release -p mulapin -- --nodes 20000 --links 60000 --seed 7
```

That makes up a network with links, to measure speed with. `--rows 5000` makes up sample data instead.

`--help` lists them all.

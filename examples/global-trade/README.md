# Global trade

`global-trade.json` is what **File > Examples > Global Trade** opens: about 6,000 years of trade as one network, from
lapis lazuli and copper around 4000 BCE to container ships and flights today. The
[guide](https://n3rdw1z4rd.github.io/mulapin/samples.html#global-trade) says what to try with it.

| Kind | What it is |
|---|---|
| **route** | A trade route or network, such as the Silk Road or the Suez Canal. **mode** says how: caravan, road, river, sea, canal, rail, air or pipeline. |
| **place** | A city, port, market or region on those routes |
| **good** | What was traded |
| **power** | An empire, state, culture or people |
| **company** | A company, guild or other organization |
| **event** | Something that changed trade |
| **Roman town** | A town on the Roman roads, as they were around 150 CE, linked to the next towns along them |
| **airport** | An airport, linked to those that at least three airlines flew to without a stop, and to a place within 25 miles |

Routes, companies and events are linked to the places, goods and powers they had to do with.

## How far to trust it

- **It's a selection**, made for this example and not by a historian. What's missing wasn't necessarily
  unimportant.
- **Every link of a route, company or event is mentioned in a source.** The script drops a link if the articles in **source** and
  **second source** don't mention what it leads to. Being mentioned isn't proof, so read the article
  before you rely on one.
- **Years below 0 are BCE**, so -130 is 130 BCE. **dates** is `approximate` if the article doesn't have that
  year of the start. Most years before 1500 are rough, even where it does.
- **start** of a place, good or power is when it first has a part in this network, not when it began. No place or former
  empire starts before it was founded, where that's known. Modern states stand for what was there before them, too.
- **evidence** is `reconstructed from finds` for routes known from what was dug up, such as obsidian far from its volcano.
- **A route's place on the globe** is the middle of its stops. Goods have none, and neither do some peoples and events,
  so **on a globe** hides them.
- **Roman roads** are linked along the shortest way between towns. Not every road was in use at the same time.
- **Flights** are from 2014, the last year of that data, so they aren't what's flown today.
- **Forced trade is in it.** The network has the trade in enslaved people, because much of world trade was
  built on it.
- Not in it: ship positions, amounts and prices.

## Where it's from

| What | From | License |
|---|---|---|
| Routes, companies, events and their years | Put together for this example in [`source/`](source), and checked against the Wikipedia articles that each one names. No text is copied from them. | ODbL 1.0, like the whole |
| Coordinates, countries, founding years and short descriptions | [Wikidata](https://www.wikidata.org) | [CC0](https://creativecommons.org/publicdomain/zero/1.0/) |
| Roman roads | [Itiner-e](https://doi.org/10.5281/zenodo.17122148), static version 2024, by P. de Soto, A. Pažout, T. Brughmans and others | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |
| Roman towns | The [Digital Atlas of the Roman Empire](https://github.com/klokantech/roman-empire) by Johan Åhlfeldt. Roads and towns are by way of [By road and by sea](https://github.com/Tristan-Hotham/roman-travel-times) by Tristan Hotham (2026). | CC BY 4.0 |
| Airports and flights | [OpenFlights](https://openflights.org/data) | [ODbL 1.0](https://opendatacommons.org/licenses/odbl/1-0/) |

The towns and roads were changed: only towns are left, with a link wherever a road leads from one to the next.

## License

Unlike the rest of this repository, `global-trade.json` and the tables in `source/` are made available under the
[Open Database License 1.0](https://opendatacommons.org/licenses/odbl/1-0/). You may use, share and change them if
you name these sources and share a changed database under the same license.

## Make it again

```bash
python3 -I make-global-trade.py downloads
```

It needs Python 3.9 or later and nothing else. The first time takes about ten minutes, because Wikipedia asks for patience. Later
runs use what's in `downloads`. To add a route, add a row to `source/routes.csv` with the exact title of its article, and
of those of its stops, and run it again. It lists every link it dropped.

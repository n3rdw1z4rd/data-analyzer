"""Builds global-trade.json from the tables in source/ and from downloaded data.

    python3 -I make-global-trade.py FOLDER

FOLDER keeps what is downloaded, so that a second run needs no network. README.md says
where everything is from. The rule for the history: a link stays only if the article about
one of its two ends mentions the other.
"""

import csv
import gzip
import hashlib
import heapq
import json
import math
import re
import sys
import time
import urllib.parse
import urllib.request
from collections import defaultdict
from pathlib import Path

HERE = Path(__file__).resolve().parent
CACHE = Path(sys.argv[1]) if len(sys.argv) > 1 else sys.exit(__doc__)
AGENT = {"User-Agent": "example-dataset-builder/1.0"}
WIKIPEDIA = "https://en.wikipedia.org/wiki/"
ROMAN = "https://raw.githubusercontent.com/Tristan-Hotham/roman-travel-times/HEAD/data/"
FLIGHTS = "https://raw.githubusercontent.com/jpatokal/openflights/master/data/"
# A flight connection is kept if at least this many airlines flew it.
AIRLINES = 3
# An airport belongs to a place, or a Roman town is a place, within these distances, in miles.
NEAR_AIRPORT, SAME_TOWN = 25, 5
# The file is also inside the app, so it says this itself.
ABOUT = {
    "license": "Open Database License 1.0, https://opendatacommons.org/licenses/odbl/1-0/",
    "sources": "Wikidata (CC0). Itiner-e, de Soto, Pažout, Brughmans et al. 2025 (CC BY 4.0). "
               "Digital Atlas of the Roman Empire, Johan Åhlfeldt (CC BY). By road and by sea, "
               "Tristan Hotham 2026 (CC BY 4.0). OpenFlights (ODbL 1.0).",
    "more": "https://github.com/n3rdw1z4rd/mulapin/tree/main/examples/global-trade",
}
PERIODS = [(500, "Ancient"), (1500, "Medieval"), (1800, "Early modern"), (1945, "Industrial")]


def download(url, name, data=None):
    """The file at `url`, kept under `name` and a mark for exactly this question."""
    mark = hashlib.sha256(url.encode() + (data or b"")).hexdigest()[:8]
    path = CACHE / f"{mark}-{name}"
    if not path.exists():
        for attempt in range(40):
            try:
                request = urllib.request.Request(url, data, AGENT)
                path.write_bytes(urllib.request.urlopen(request, timeout=90).read())
                time.sleep(5)
                break
            except OSError as error:
                # Sites say how long to wait before asking again.
                wait = (getattr(error, "headers", None) or {}).get("retry-after", 0)
                time.sleep(max(int(wait), 20 + 5 * attempt))
        else:
            sys.exit(f"{url} can't be downloaded")
    return path.read_bytes()


def wikidata(query, name):
    """The rows that Wikidata's query service answers with."""
    data = urllib.parse.urlencode({"query": query, "format": "json"}).encode()
    found = json.loads(download("https://query.wikidata.org/sparql", name, data))
    return [{k: v["value"] for k, v in row.items()} for row in found["results"]["bindings"]]


def articles(titles, name="articles"):
    """The text of Wikipedia articles."""
    texts = {}
    for start in range(0, len(titles), 40):
        query = {
            "action": "query", "prop": "revisions", "rvprop": "content", "rvslots": "main",
            "redirects": 1, "format": "json", "formatversion": 2,
            "titles": "|".join(titles[start:start + 40]),
        }
        url = "https://en.wikipedia.org/w/api.php?" + urllib.parse.urlencode(query)
        found = json.loads(download(url, f"{name}-{start}.json"))["query"]
        renamed = {r["from"]: r["to"] for k in ("normalized", "redirects") for r in found.get(k, [])}
        pages = {p["title"]: p for p in found["pages"]}
        for title in titles[start:start + 40]:
            final = title
            while final in renamed:
                final = renamed[final]
            page = pages.get(final, {})
            if "revisions" in page:
                texts[title] = page["revisions"][0]["slots"]["main"]["content"]
    return texts


def rows(name):
    with open(HERE / "source" / f"{name}.csv", encoding="utf-8", newline="") as file:
        return list(csv.DictReader(file))


def split(text):
    return [part for part in (text or "").split(";") if part]


def year(text):
    return int(text) if text else None


def period(start):
    """The period that a year is in. Negative years are BCE."""
    return next((name for end, name in PERIODS if start < end), "Contemporary")


def point(text):
    """Longitude and latitude from Wikidata's `Point(1.5 2.5)`."""
    found = re.match(r"Point\((\S+) (\S+)\)", text or "")
    return (float(found[1]), float(found[2])) if found else None


def miles(a, b):
    """The distance between two places around the globe."""
    (x1, y1), (x2, y2) = ((math.radians(v) for v in p) for p in (a, b))
    h = math.sin((y2 - y1) / 2) ** 2 + math.cos(y1) * math.cos(y2) * math.sin((x2 - x1) / 2) ** 2
    return 7917.5 * math.asin(math.sqrt(min(1, h)))


def middle(points):
    """The point on the globe in the middle of others."""
    total = [0.0, 0.0, 0.0]
    for x, y in points:
        x, y = math.radians(x), math.radians(y)
        for i, v in enumerate((math.cos(y) * math.cos(x), math.cos(y) * math.sin(x), math.sin(y))):
            total[i] += v
    x, y, z = total
    return math.degrees(math.atan2(y, x)), math.degrees(math.atan2(z, math.hypot(x, y)))


class Network:
    def __init__(self):
        self.nodes, self.links = {}, {}

    def add(self, name, kind, at=None, **details):
        assert name not in self.nodes, f"{name} is there twice"
        node = {"id": name, "kind": kind, **details}
        if at:
            node["longitude"], node["latitude"] = round(at[0], 4), round(at[1], 4)
        self.nodes[name] = {k: v for k, v in node.items() if v not in (None, "")}

    def link(self, a, b):
        assert a in self.nodes and b in self.nodes and a != b, (a, b)
        self.links[tuple(sorted((a, b)))] = None


def plain(title):
    """A title without what only tells it apart: `Tripoli, Libya` is `Tripoli`."""
    return re.sub(r" \(.*\)$|, .*$", "", title)


def history(net):
    tables = {name: rows(name) for name in ("routes", "organizations", "events")}
    records = [row for table in tables.values() for row in table]
    titles = {r["article"] for r in records}
    for r in records:
        for column in ("stops", "places", "goods", "powers"):
            titles.update(split(r.get(column)))
    titles = sorted(titles)

    # What Wikidata says about each of them.
    facts, others = {}, defaultdict(set)
    for r in rows("names"):
        others[r["name"]].update(split(r["also"]))
    for start in range(0, len(titles), 150):
        part = " ".join(
            f"<{WIKIPEDIA}{urllib.parse.quote(t.replace(' ', '_'), safe='/:,()!*;@')}>"
            for t in titles[start:start + 150]
        )
        query = """SELECT ?a ?i ?c ?d ?country ?capital WHERE {
            VALUES ?a { %s } ?a schema:about ?i .
            OPTIONAL { ?i wdt:P625 ?c } OPTIONAL { ?i wdt:P36/wdt:P625 ?capital }
            OPTIONAL { ?i schema:description ?d FILTER(LANG(?d) = "en") }
            OPTIONAL { ?i wdt:P17/rdfs:label ?country FILTER(LANG(?country) = "en") }
        } ORDER BY ?a ?c ?capital ?country""" % part
        for row in wikidata(query, f"facts-{start}.json"):
            title = urllib.parse.unquote(row["a"].removeprefix(WIKIPEDIA)).replace("_", " ")
            facts.setdefault(title, row)
        query = """SELECT ?a ?l WHERE { VALUES ?a { %s } ?a schema:about ?i .
            ?i skos:altLabel|rdfs:label ?l FILTER(LANG(?l) = "en") }""" % part
        for row in wikidata(query, f"names-{start}.json"):
            title = urllib.parse.unquote(row["a"].removeprefix(WIKIPEDIA)).replace("_", " ")
            others[title].add(row["l"])
    missing = [t for t in titles if t not in facts]
    assert not missing, f"no such article: {missing}"

    main = sorted({r["article"] for r in records})
    texts = articles(main) | articles(sorted({r["also"] for r in records} - {"", *main}), "more")
    unread = [r["name"] for r in records if r["article"] not in texts]
    assert not unread, f"articles that couldn't be read: {unread}"
    words = {title: " ".join(re.sub(r"[\[\]']{2,}", "", text).lower().split())
             for title, text in texts.items()}
    # Some routes need a second article.
    for r in records:
        r["texts"] = words[r["article"]] + " \n " + words.get(r["also"], "")
    unread = [r["also"] for r in records if r["also"] and r["also"] not in texts]
    assert not unread, f"articles that couldn't be read: {unread}"

    def says(text, title):
        """Whether a text mentions something, by any of its names."""
        names = {title, plain(title), *others[title]}
        names |= {n + "s" for n in names} | {n[:-1] for n in names if n.endswith("s")}
        return any(
            re.search(r"(?<!\w)" + re.escape(n.lower()) + r"(?!\w)", text)
            for n in names if len(n) > 1
        )

    # Short names where they are clear.
    used = defaultdict(set)
    for t in titles:
        used[plain(t)].add(t)
    taken = {r["name"] for r in records}
    shown = {t: plain(t) if len(used[plain(t)]) == 1 else t for t in titles}
    shown |= {"Slavery": "Enslaved people", "Cedrus libani": "Cedar of Lebanon",
              "Magan (civilization)": "Magan"}

    # Keep what the articles mention.
    dropped, kept = [], []
    first, kinds = {}, {}
    for kind, column in (("place", "stops"), ("place", "places"), ("good", "goods"),
                         ("power", "powers")):
        for table, records_there in tables.items():
            for r in records_there:
                for title in split(r.get(column)):
                    if title not in (r["article"], r["also"]) and not says(r["texts"], title):
                        dropped.append((r["name"], title))
                        continue
                    # A city state is one thing, as is a company that was a power.
                    kinds.setdefault(title, kind)
                    first[title] = min(first.get(title, 9999), year(r["start"]))
                    kept.append((r["name"], title))

    # A route can be older than a place or a power on it, which joined it when it began. Modern
    # states only took the place of others, so nothing is said about when those began.
    which = {"place": "?i wdt:P571 ?s", "power": "?i wdt:P571 ?s; wdt:P576 ?e"}
    by_hand = {r["name"]: r["since"] for r in rows("names") if r["since"]}
    for kind, pattern in which.items():
        ids = {facts[t]["i"]: t for t in sorted(kinds) if kinds[t] == kind}
        query = "SELECT ?i (MIN(?s) AS ?start) WHERE { VALUES ?i { %s } %s } GROUP BY ?i" % (
            " ".join(f"<{i}>" for i in ids), pattern)
        for row in wikidata(query, f"began-{kind}.json"):
            # Wikidata has a year 0, so its year -330 is 331 BCE.
            began = re.match(r"-?\d+", row["start"])
            if not began:
                continue  # Known to be unknown.
            began = int(began[0])
            began -= began <= 0
            title = ids[row["i"]]
            if title not in by_hand:
                first[title] = max(first[title], began)
    for title, since in by_hand.items():
        # "any" is for where Wikidata has the year of a reform.
        if since != "any":
            first[title] = max(first[title], int(since)) if kinds[title] == "place" else int(since)

    for title, kind in kinds.items():
        name = shown[title]
        if name in taken:
            continue
        fact = facts[title]
        # Powers are where their middle or their capital is. Goods come from many places.
        at = point(fact.get("c")) or (point(fact.get("capital")) if kind == "power" else None)
        net.add(name, kind, None if kind == "good" else at, start=first[title],
                period=period(first[title]), country=fact.get("country") if kind == "place" else None,
                description=fact.get("d"),
                source=WIKIPEDIA + title.replace(" ", "_"))

    ends = defaultdict(list)
    for name, title in dict.fromkeys(kept):
        ends[name].append(title)
    for table, records_there in tables.items():
        for r in records_there:
            places = [t for t in ends[r["name"]] if kinds[t] == "place"]
            spots = [p for p in (point(facts[t].get("c")) for t in places) if p]
            goods = [shown[t] for t in ends[r["name"]] if kinds[t] == "good"]
            start, end = year(r["start"]), year(r["end"])
            is_stated = re.search(rf"(?<!\d){abs(start)}(?!\d)", r["texts"])
            about = [shown[t] for t in places]
            description = ("Through " if table == "routes" else "At ") + ", ".join(about) if about else ""
            if goods:
                description += ("; " if description else "") + "goods: " + ", ".join(goods)
            # A route is in the middle of its stops, and the rest at their first place.
            at = (middle(spots) if table == "routes" else spots[0]) if spots else None
            kind = {"routes": "route", "organizations": "company", "events": "event"}[table]
            evidence = {"finds": "reconstructed from finds", "records": "documented"}
            net.add(r["name"], kind, at, mode=r.get("mode"), start=start, end=end,
                    period=period(start), dates="in the source" if is_stated else "approximate",
                    evidence=evidence.get(r.get("evidence")), description=description,
                    source=WIKIPEDIA + r["article"].replace(" ", "_"),
                    **{"second source": r["also"] and WIKIPEDIA + r["also"].replace(" ", "_")})
    for name, title in kept:
        if shown[title] != name:
            net.link(name, shown[title])

    # Companies and events also name routes and companies. They are mentioned either way.
    by_name = {r["name"]: r for r in records}
    for r in records:
        for other in split(r.get("routes")) + split(r.get("organizations")):
            a, b = r, by_name[other]
            if a["article"] == b["article"] or any(
                says(x["texts"], name) for x, y in ((a, b), (b, a)) for name in (y["name"], y["article"])
            ):
                net.link(r["name"], other)
            else:
                dropped.append((r["name"], other))
    alone = {n for n in net.nodes} - {n for link in net.links for n in link}
    for name in alone:
        del net.nodes[name]
    print(f"{len(dropped)} links that the articles don't mention were left out:")
    print("\n".join(f"  {a}: {b}" for a, b in dropped))
    print("left out because nothing leads to them:", sorted(alone))


def nearest(net, at, kinds, within):
    found = [(miles(at, (n["longitude"], n["latitude"])), name) for name, n in net.nodes.items()
             if n["kind"] in kinds and "longitude" in n]
    distance, name = min(found, default=(9999, None))
    return name if distance <= within else None


def roman_roads(net):
    """The towns on the Roman roads, each linked to the next ones along them."""
    towns = list(csv.DictReader(download(ROMAN + "major_places.csv", "towns.csv").decode().splitlines()))
    roads = json.loads(gzip.decompress(download(ROMAN + "roads.geojson.gz", "roads.geojson.gz")))
    ways = defaultdict(list)
    for road in roads["features"]:
        line = [tuple(p[:2]) for p in road["geometry"]["coordinates"]]
        length = sum(miles(a, b) for a, b in zip(line, line[1:]))
        # Roads meet where they end at the same coordinates.
        ends = [(round(x, 4), round(y, 4)) for x, y in (line[0], line[-1])]
        ways[ends[0]].append((length, ends[1]))
        ways[ends[1]].append((length, ends[0]))
    nodes = csv.DictReader(download(ROMAN + "nodes.csv", "nodes.csv").decode().splitlines())
    spot = {n["node"]: (round(float(n["lon"]), 4), round(float(n["lat"]), 4)) for n in nodes}

    names, at_spot = {}, {}
    for town in towns:
        at = float(town["lon"]), float(town["lat"])
        same = nearest(net, at, {"place"}, SAME_TOWN)
        name = same or town["name"].lstrip("*")
        if name in net.nodes and not same:
            name = f"{name} ({town['modern'] or town['node']})"
        if name not in net.nodes:
            modern = f"today {town['modern']}" if town["modern"] else ""
            net.add(name, "Roman town", at, mode="road", start=150, period="Ancient",
                    dates="approximate", evidence="documented", description=modern,
                    source="https://doi.org/10.5281/zenodo.17122148")
        names[town["node"]] = name
        at_spot.setdefault(spot[town["node"]], name)

    # Walk from all towns at once. Where two walks meet, the towns are neighbors.
    near, queue = {}, [(0.0, at, name) for at, name in sorted(at_spot.items())]
    heapq.heapify(queue)
    while queue:
        distance, at, name = heapq.heappop(queue)
        if at in near:
            continue
        near[at] = name
        for length, other in ways[at]:
            if other not in near:
                heapq.heappush(queue, (distance + length, other, name))
    for at, leads in ways.items():
        for _, other in leads:
            a, b = near.get(at), near.get(other)
            if a and b and a != b:
                net.link(a, b)


def flights(net):
    """Airports, and the connections that several airlines flew."""
    airports = {a[0]: a for a in csv.reader(download(FLIGHTS + "airports.dat", "airports.dat").decode().splitlines())}
    airlines = defaultdict(set)
    for r in csv.reader(download(FLIGHTS + "routes.dat", "routes.dat").decode().splitlines()):
        airline, a, b, shared, stops = r[0], r[3], r[5], r[6], r[7]
        if a in airports and b in airports and a != b and stops == "0" and shared != "Y":
            airlines[tuple(sorted((a, b), key=int))].add(airline)
    pairs = [pair for pair, by in airlines.items() if len(by) >= AIRLINES]
    names = {}
    for key in sorted({a for pair in pairs for a in pair}, key=int):
        _, name, city, country, code, _, y, x = airports[key][:8]
        names[key] = f"{name} ({code})"
        at = float(x), float(y)
        place = nearest(net, at, {"place"}, NEAR_AIRPORT)
        net.add(names[key], "airport", at, mode="air", start=2014, period="Contemporary",
                dates="in the source", evidence="documented", country=country,
                description=f"Airport of {city}", source="https://openflights.org/data")
        if place:
            net.link(names[key], place)
    for a, b in pairs:
        net.link(names[a], names[b])


def main():
    CACHE.mkdir(parents=True, exist_ok=True)
    net = Network()
    history(net)
    roman_roads(net)
    flights(net)

    # Some trade never touched the rest of the world, which is worth seeing. But a few airports
    # or towns on their own only mean that the data about them ends there.
    around = defaultdict(set)
    for a, b in net.links:
        around[a].add(b)
        around[b].add(a)
    seen, kept, parts = set(), set(), 0
    for name in net.nodes:
        part, todo = set(), [name]
        while todo:
            n = todo.pop()
            if n not in seen:
                seen.add(n)
                part.add(n)
                todo.extend(around[n])
        if any(net.nodes[n]["kind"] == "route" for n in part):
            kept |= part
            parts += 1
    print(parts, "separate networks. Left out:", [n for n in net.nodes if n not in kept])

    nodes = [n for name, n in net.nodes.items() if name in kept]
    links = [{"source": a, "target": b} for a, b in net.links if a in kept]
    line = lambda item: json.dumps(item, ensure_ascii=False, separators=(",", ":"))
    with open(HERE / "global-trade.json", "w", encoding="utf-8", newline="\n") as file:
        file.write('{"directed":false,\n"metadata":' + line(ABOUT))
        file.write(',\n"nodes":[\n' + ",\n".join(map(line, nodes)))
        file.write('\n],\n"links":[\n' + ",\n".join(map(line, links)) + "\n]}\n")
    counts = defaultdict(int)
    for n in nodes:
        counts[n["kind"]] += 1
    print(len(nodes), "nodes,", len(links), "links:", dict(counts))


main()

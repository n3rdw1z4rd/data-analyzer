"""Makes solar-system.csv from the data of Wakusei Planets, see README.md here.

    python3 make-solar-system.py PACKAGE ELEMENTS.csv BODIES.csv solar-system.csv

PACKAGE is the unpacked npm package; the two tables are from the same project's releases.
The package's files are read as text. None of its code is run.
"""

import csv
import json
import re
import sys
from pathlib import Path

AU = 149_597_870.7  # Kilometres.
EPOCH = 2_461_200.5  # 9 June 2026, the day that all angles are for.
UNIX = 2_440_587.5  # The start of 1970, on the same scale of days.

COLUMNS = [
    "name", "kind", "group", "orbits", "distance (AU)", "eccentricity", "inclination",
    "period (days)", "radius (km)", "magnitude", "discovered", "discoverer",
    "ascending node", "periapsis", "mean anomaly",
]  # fmt: skip
# What the package calls a group, then what kind of body that is and what to call it.
BELTS = {
    "main": ("asteroid", "main belt"),
    "main-belt": ("asteroid", "main belt"),
    "hilda": ("asteroid", "Hildas"),
    "trojan": ("asteroid", "Jupiter Trojans"),
    "near-earth": ("asteroid", "near-Earth asteroids"),
    "centaur": ("centaur", "Centaurs"),
    "classical": ("trans-Neptunian object", "Kuiper belt, classical"),
    "resonant": ("trans-Neptunian object", "Kuiper belt, resonant"),
    "scattered": ("trans-Neptunian object", "Kuiper belt, scattered"),
    "trans-neptunian": ("trans-Neptunian object", "other far objects"),
}
FAMOUS = {
    "bennu": ("101955 Bennu", *BELTS["near-earth"]),
    "eros": ("433 Eros", *BELTS["near-earth"]),
    "vesta": ("4 Vesta", *BELTS["main"]),
    "pallas": ("2 Pallas", *BELTS["main"]),
    "chiron": ("2060 Chiron", *BELTS["centaur"]),
    "pholus": ("5145 Pholus", *BELTS["centaur"]),
    "halley": ("1P/Halley", "comet", "comet"),
    "arrokoth": ("486958 Arrokoth", *BELTS["classical"]),
}
DWARFS = ["pluto", "ceres", "haumea", "makemake", "eris", "orcus", "quaoar", "gonggong", "sedna"]


def number(text):
    return None if text in ("", "\\N", None) else float(text)


def table(text, name):
    """A list from a JavaScript file."""
    body = re.search(rf"export const {name} = (\[.*?\n\]);", text, re.S).group(1)
    return json.loads(re.sub(r",\s*([\]}])", r"\1", body))


def objects(text, name):
    """An object of flat objects from a JavaScript file."""
    body = re.search(rf"export const {name} = \{{(.*?)\n\}};", text, re.S).group(1)
    found = {}
    for key, fields in re.findall(r"^\s*(\w+): \{(.*?)\},$", body, re.M):
        pairs = re.findall(r'(\w+): ("[^"]*"|[-\d.e]+)', fields)
        found[key] = {k: json.loads(v) for k, v in pairs}
    return found


def main(package, elements, bodies, out):
    data = Path(package) / "dist"
    read = lambda path: (data / path).read_text(encoding="utf-8")
    rows = []

    def add(name, kind, group, orbits, a=None, e=None, i=None, node=None, peri=None,
            anomaly=None, period=None, radius=None, magnitude=None, year=None, by=None):  # fmt: skip
        if period is None and a and orbits == "Sun":
            period = 365.25636 * a**1.5
        rows.append([name, kind, group, orbits, a, e, i, period, radius, magnitude, year, by,
                     node, peri, anomaly])  # fmt: skip

    planets = {}
    for row in csv.DictReader(open(elements, encoding="utf-8")):
        planets.setdefault(row["id"], row)
    radii = {}
    for row in csv.DictReader(open(bodies, encoding="utf-8")):
        radii[row["id"]] = number(row["radiusKm"])
        if row["kind"] == "star":
            add("Sun", "star", "star", None, radius=radii["sun"])
        elif row["kind"] == "planet":
            add_planet(add, row["nameEn"], "planet", planets[row["id"]], radii[row["id"]])

    dwarfs = objects(read("data/dwarf.js"), "DWARF_ELEMENTS")
    known = table(read("data/asteroids.js"), "ASTEROID_TABLE")
    details = {k["name"]["en"].lower(): k for k in known}
    for body in DWARFS:
        radius = radii.get(body)
        if radius is None and details.get(body, {}).get("diameterKm"):
            radius = details[body]["diameterKm"] / 2
        if body == "pluto":
            add_planet(add, "Pluto", "dwarf planet", planets[body], radius)
            continue
        o = dwarfs[body]
        add(body.capitalize(), "dwarf planet", "dwarf planet", "Sun", o["a"], o["e"], o["i"],
            o["node"], o["w"], o["m"], radius=radius)  # fmt: skip

    extra = objects(read("data/dwarf.js"), "DWARF_MOON_ORBITS")
    for m in table(read("data/moon-catalogue.js"), "MOON_CATALOGUE_ROWS"):
        code, name, designation, _, parent, _, year, by, _, o = m[:10]
        group = "other moons" if m[18] == "none" else f"{m[18]} moons"
        if m[18] in ("norse", "inuit", "gallic", "carme", "ananke", "pasiphae", "himalia",
                     "carpo", "themisto", "valetudo"):  # fmt: skip
            group = group[0].upper() + group[1:]
        orbit = {}
        if o:
            orbit = dict(a=o[2] / AU, e=o[3], peri=o[4], i=o[6], node=o[7], period=o[8],
                         anomaly=(o[5] + 360 * (EPOCH - o[1]) / o[8]) % 360)  # fmt: skip
        elif code in extra:
            o = extra[code]
            days = EPOCH - (o["epoch"] / 86_400_000 + UNIX)
            orbit = dict(a=o["a"] / AU, e=o["e"], peri=o["w"], i=o["i"], node=o["node"],
                         period=360 / o["sid"], anomaly=(o["m"] + o["sid"] * days) % 360)  # fmt: skip
        add(name or designation, "moon", group, parent.capitalize(), **orbit,
            radius=m[10], year=year, by=by)  # fmt: skip

    # The most famous ones are in a file of their own.
    for body, o in objects(read("data/minor.js"), "MINOR_ELEMENTS").items():
        name, kind, group = FAMOUS[body]
        days = EPOCH - (o["epoch"] / 86_400_000 + UNIX)
        add(name, kind, group, "Sun", o["a"], o["e"], o["i"], o["node"], o["w"],
            (o["m"] + o["n"] * days) % 360, radius=radii.get(body))  # fmt: skip

    belts = re.findall(r'"([\w-]+)": "((?:[^"\\]|\\.)*)"', read("belts/data.js"))
    small = {}
    for belt, text in belts:
        for line in json.loads(f'"{text}"').split("\n"):
            name, *values = line.split("|")
            small[name] = [belt, *map(float, values)]
    # A hundred of them have more details. Some of those aren't in the belts.
    more = {}
    for k in known:
        english = k["name"]["en"]
        if english.lower() in DWARFS:
            continue
        numbered = f"{k['number']} {english}" if k.get("number") else english
        names = [numbered, str(k.get("number")), english, k.get("designation")]
        name = next((n for n in names if n in small), numbered)
        more[name] = k
        if name not in small:
            o = k["elements"]
            small[name] = [k["kind"], o["a"], o["e"], o["i"], o["node"], o["peri"], o["ma"], k["H"]]
    for name, (belt, a, e, i, node, peri, anomaly, magnitude) in small.items():
        plain = re.sub(r"^\d+ ", "", name).lower()
        if plain in DWARFS:
            continue
        kind, group = BELTS[belt]
        if belt == "trojan" and a < 4.5:
            group = "other Trojans"
        k = more.get(name, {})
        radius = k["diameterKm"] / 2 if k.get("diameterKm") else None
        add(name, kind, group, "Sun", a, e, i, node, peri, anomaly, radius=radius,
            magnitude=magnitude, year=k.get("discoveryYear"))  # fmt: skip

    names = [row[0] for row in rows]
    assert len(names) == len(set(names)), "two bodies have the same name"
    assert {row[3] for row in rows} - {None} <= set(names), "something orbits a stranger"
    with open(out, "w", newline="", encoding="utf-8") as file:
        write = csv.writer(file, lineterminator="\n")
        write.writerow(COLUMNS)
        for row in rows:
            write.writerow([f"{v:.7g}" if isinstance(v, float) else v for v in row])
    print(len(rows), "bodies")


def add_planet(add, name, kind, o, radius):
    """Planets have angles for the year 2000, and how much those change in a day."""
    o = {k: number(v) for k, v in o.items() if k not in ("id", "parent", "elementKind", "frame", "source")}
    days = EPOCH - (o["epochMs"] / 86_400_000 + UNIX)
    turned = o["meanLongitudeRate"] - o["periapsisRate"] - o["nodeRate"]
    add(name, kind, kind, "Sun", o["aAu"], o["eccentricity"], o["inclination"], o["node"],
        o["argumentPeriapsis"], (o["meanAnomaly"] + turned * days) % 360, radius=radius)  # fmt: skip


main(*sys.argv[1:])

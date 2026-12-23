#!/usr/bin/env python3
"""Makes src-tauri/src/videos/films.tsv.gz, TidyAI's list of films.

Source: Wikidata, whose data is in the public domain (CC0). Asks for one release year
at a time. Run it again before a release to add new films:

    python3 scripts/film-list.py
"""

import collections
import datetime
import gzip
import json
import pathlib
import time
import urllib.parse
import urllib.request

OUT = pathlib.Path(__file__).parent.parent / "src-tauri/src/videos/films.tsv.gz"
API = "https://query.wikidata.org/sparql"

# In the order of GENRES in src-tauri/src/videos/films.rs. A film has a genre if the
# name of one of its genres on Wikidata has one of these words.
GENRES = [
    ("animat", "anime", "cartoon", "stop motion"),
    ("documentar", "docu", "concert film"),
    ("horror", "slasher", "zombie", "vampire"),
    ("science fiction", "sci-fi", "cyberpunk", "space opera", "dystopian", "kaiju"),
    ("western",),
    ("war film", "anti-war", "war drama", "war comedy"),
    ("fantasy", "fairy tale", "sword and sorcery"),
    ("musical",),
    ("mystery", "whodunit", "detective"),
    ("crime", "gangster", "heist", "mafia", "film noir", "neo-noir", "police"),
    ("thriller", "suspense"),
    ("action", "martial arts", "superhero", "kung fu"),
    ("adventure", "swashbuckler", "pirate"),
    ("romance", "romantic", "love story"),
    ("comedy", "comedic", "parody", "satir"),
    ("family", "children"),
    ("drama", "melodrama", "biographical", "historical"),
]

QUERY = """
SELECT ?film ?title (GROUP_CONCAT(DISTINCT ?g; separator="|") AS ?genres) WHERE {{
  ?film wdt:P577 ?date .
  FILTER("{year}-01-01T00:00:00Z"^^xsd:dateTime <= ?date && ?date < "{next}-01-01T00:00:00Z"^^xsd:dateTime)
  ?film wdt:P31/wdt:P279* wd:Q11424 ; wikibase:sitelinks ?links ; wdt:P136 ?genre .
  FILTER(?links >= 2)
  ?genre rdfs:label ?g . FILTER(LANG(?g) = "en")
  {{ ?film rdfs:label ?title . FILTER(LANG(?title) IN ("en", "mul")) }}
  UNION {{ ?film wdt:P1476 ?title }}
}} GROUP BY ?film ?title
"""


def ask(year):
    query = urllib.parse.urlencode({"query": QUERY.format(year=year, next=year + 1)})
    request = urllib.request.Request(
        API,
        data=query.encode(),
        headers={"Accept": "application/sparql-results+json", "User-Agent": "tidyai-film-list/1.0"},
    )
    for attempt in range(4):
        try:
            with urllib.request.urlopen(request, timeout=90) as answer:
                return json.load(answer)["results"]["bindings"]
        except (OSError, json.JSONDecodeError) as error:
            print(f"{year}: {error}")
            time.sleep(10 * 2**attempt)
    raise SystemExit(f"No answer for {year}")


def bits(genres):
    names = genres.lower().split("|")
    return sum(1 << i for i, words in enumerate(GENRES) if any(w in n for n in names for w in words))


def main():
    # A film can have several release dates. The first is the one people write.
    first, genres, titles = {}, collections.Counter(), collections.defaultdict(set)
    for year in range(1900, datetime.date.today().year + 1):
        for row in ask(year):
            film = row["film"]["value"]
            first.setdefault(film, year)
            genres[film] |= bits(row["genres"]["value"])
            titles[film].add(" ".join(row["title"]["value"].split()))
        print(year, len(first))
    lines = {
        (title, first[film], genres[film])
        for film in first
        if genres[film]
        for title in titles[film]
        if title
    }
    text = "".join(f"{t}\t{y}\t{g}\n" for t, y, g in sorted(lines))
    # Without a time inside, the same list gives the same file.
    OUT.write_bytes(gzip.compress(text.encode(), 9, mtime=0))
    print(f"{len(lines):,} lines, {OUT.stat().st_size:,} bytes")


if __name__ == "__main__":
    main()

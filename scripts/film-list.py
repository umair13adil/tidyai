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
    ("documentar", "concert film"),
    ("horror", "slasher", "splatter", "zombie", "vampire"),
    ("science fiction", "sci-fi", "cyberpunk", "space opera", "dystopian", "kaiju"),
    ("western",),
    ("war film", "anti-war", "war drama", "war comedy"),
    ("fantasy", "fairy tale", "sword and sorcery"),
    ("mystery", "whodunit", "detective"),
    ("crime", "gangster", "heist", "mafia", "film noir", "neo-noir", "police"),
    ("thriller", "suspense", "spy film"),
    ("action", "martial arts", "superhero", "kung fu"),
    ("adventure", "swashbuckler", "pirate"),
    ("comedy", "comedic", "parody", "satir", "mockumentary"),
    ("romance", "romantic", "love story"),
    ("family", "children"),
    ("musical",),
    ("drama", "melodrama", "biographical", "historical", "coming-of-age"),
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

# Wikidata often says that a film is animated in what it is, not in its genre.
ANIMATED = """
SELECT DISTINCT ?film WHERE { ?film wdt:P31/wdt:P279* wd:Q202866 ; wikibase:sitelinks ?links . FILTER(?links >= 2) }
"""

LINKS = "SELECT ?film ?links WHERE {{ VALUES ?film {{ {films} }} ?film wikibase:sitelinks ?links }}"


def ask(query):
    query = urllib.parse.urlencode({"query": query})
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
            print(error)
            time.sleep(10 * 2**attempt)
    raise SystemExit("Wikidata gave no answer. Try again later.")


def bits(genres):
    # Films with actors and drawn effects, such as Avatar, are not animated films.
    names = [n for n in genres.lower().split("|") if not n.startswith("live-action")]
    return sum(1 << i for i, words in enumerate(GENRES) if any(w in n for n in names for w in words))


def main():
    animated = {row["film"]["value"] for row in ask(ANIMATED)}
    # A film can have several release dates. The first is the one people write.
    first, genres, titles = {}, collections.Counter(), collections.defaultdict(set)
    for year in range(1900, datetime.date.today().year + 1):
        for row in ask(QUERY.format(year=year, next=year + 1)):
            film = row["film"]["value"]
            first.setdefault(film, year)
            genres[film] |= bits(row["genres"]["value"]) | (film in animated)
            titles[film].add(" ".join(row["title"]["value"].split()))
        print(year, len(first))
    same = collections.defaultdict(list)
    for film in sorted(first):
        for title in titles[film]:
            if title and genres[film]:
                same[title, first[film]].append(film)
    # Of films with the same title and year, the one with most articles is kept.
    links = collections.Counter()
    unsure = sorted({film for films in same.values() if len(films) > 1 for film in films})
    for i in range(0, len(unsure), 300):
        films = " ".join(f"<{film}>" for film in unsure[i : i + 300])
        for row in ask(LINKS.format(films=films)):
            links[row["film"]["value"]] = int(row["links"]["value"])
    lines = [(title, year, genres[max(films, key=lambda f: links[f])]) for (title, year), films in same.items()]
    text = "".join(f"{t}\t{y}\t{g}\n" for t, y, g in sorted(lines))
    # Without a time inside, the same list gives the same file.
    OUT.write_bytes(gzip.compress(text.encode(), 9, mtime=0))
    print(f"{len(lines):,} lines, {OUT.stat().st_size:,} bytes")


if __name__ == "__main__":
    main()

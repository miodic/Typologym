# The Typologym corpus

The corpus is a set of domains, and each domain is one directory here with its own texts, topics, and license.
The game offers every domain that the server finds in this directory.

The texts in `wikipedia/` and `geography/` are adapted from articles of the German and the English Wikipedia.
They are licensed under the Creative Commons Attribution-ShareAlike 4.0 International license (CC BY-SA 4.0), whose legal code is in `LICENSE`.
This license covers the texts in `wikipedia/de/`, `wikipedia/en/`, `geography/de/` and `geography/en/` only, and the code of Typologym keeps its own license.

## Adding a domain

A domain is a directory `<domain>/` beside `wikipedia/`, whose name is the id of the domain.
An id is 1 to 32 lowercase ASCII letters, digits, and `-`.
The directory holds `domain.toml`, and the texts in `de/` and `en/`, one file per article and language.
A domain can offer one language or both, and a directory without `domain.toml` is not a domain.

`domain.toml` names the domain, describes it, states its license, and declares its topics:

    id = "poetry"
    license = "CC0 1.0"
    license_url = "https://creativecommons.org/publicdomain/zero/1.0/"

    [name]
    de = "Gedichte"
    en = "Poems"

    [description]
    de = "Gedichte, deren Urheberrecht abgelaufen ist."
    en = "Poems whose copyright has expired."

    [[topics]]
    id = "ballads"
    name = { de = "Balladen", en = "Ballads" }

The `id` equals the name of the directory, and each topic id follows the same rule as a domain id.
The library lists the topics in the order of the file.

Each text file follows the format that `wikipedia/` uses, a header followed by the text:

    title: Der Erlkönig
    qid: 1
    lang: de
    topic: ballads
    revision: 1
    url: https://example.org/erlkoenig
    license: CC0 1.0

The `topic` is one that `domain.toml` declares, or the server refuses to start.
The `qid` is a Wikidata id in Wikipedia's domain, and in any other domain a number of the form `Q<n>` that the domain assigns, unique per language inside the domain.
The two language versions of one text share their `qid`.
The `revision` is a number, and a new number for each change of the text, because bests and leaderboards count only the attempts on the current revision.

The text after the header is a sequence of blocks separated by blank lines: a paragraph on one line, a heading that starts with `# ` or `## `, or a block between two `~~~` lines that the game shows and the player does not type.
Inside a paragraph, `$...$` marks a formula the player types as LaTeX, and `{...}` marks text the game shows and the player skips.
A backslash escapes `$`, `{`, `}`, and `\`, and a `#` or `~` at the start of a paragraph.

## The Wikipedia domain

`wikipedia/sources.txt` lists the articles, one per line, as `topic: English title`, and each topic is one that `wikipedia/domain.toml` declares.
The German article is the one that the English article links to.
Each article has one file per language, `wikipedia/de/<slug>.txt` and `wikipedia/en/<slug>.txt`, where the slug is the English title in lowercase with `-` for spaces.
The header of each file names the title of the source article, its Wikidata id, its language, its topic, the revision the text was taken from, the URL of the article, and the license.

### What the adaptation changes

The fetcher keeps the introduction, the sections and subsections, and their paragraphs.
It drops tables, lists, figures, infoboxes, navigation boxes, quotations, footnote markers, and the trailing sections such as References, See also, Einzelnachweise, and Weblinks.
Program code and displayed formulas stay as blocks that the game shows and the player does not type, and inline formulas stay as LaTeX.
Typographic characters become characters a player can type: dashes become `-`, curly quotes become straight quotes, `…` becomes `...`, a letter with a diacritic becomes its base letter, and a superscript is written after `^`.
A German text keeps `ä`, `ö`, `ü`, and `ß`.
Any other character that a keyboard cannot type stays visible in the text, and the player skips it.

### Updating

Edit `wikipedia/sources.txt`, then run the fetcher from the repository root:

    cargo run -p fetch --release

It fetches only the articles whose revision changed since the committed file, and leaves the other files untouched.
After a change to the extraction or the adaptation, run it with `--force`, which fetches and rewrites every file:

    cargo run -p fetch --release -- --force

The fetcher reads `corpus/wikipedia` by default, and `--domain-dir DIR` names another directory in the same format.
Review the diff and commit it.

## The geography domain

`geography/` holds every current sovereign state, its capitals, and its first-level subdivisions, in 18 topics: the countries, the capitals, and the regions of each continent.
`cargo run -p fetch --release -- geography-index` writes `geography/sources.txt` and `geography/domain.toml` from Wikidata, with the Wikidata id at the end of each line as `topic: English title | Q123`, and keeps only items with an English and a German article.
A country on several continents goes to the first of Europe, Africa, Asia, North America, South America, and Oceania that Wikidata gives for it, and its capitals and regions follow it; an item that is both a capital and a region is a capital.
The texts come from a long run at one request per minute, `scripts/geography-scrape.sh`, whose `--help` says how to build the binary and how to start, watch, and stop the run.
